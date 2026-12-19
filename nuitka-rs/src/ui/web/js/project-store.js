// 当前工程的实时自动保存。
// 两种模式共用这一条提交队列：每次有效编辑交一份完整快照，最多同时写一份；
// 后端写入较慢时只保留最新的待写快照。关闭事件只用来等待最后一次提交，不是保存时机。
import { bridge, events } from './core.js';

const store = {
  initPromise: null,
  ready: false,
  enabled: true,
  blocked: false,
  blockedReason: '',
  notice: '',
  noticeClaimed: false,
  path: '',
  state: 'empty',
  revision: 0,
  committed: 0,
  savedAt: 0,
  graphState: { order: [], blocks: [], legacy: false },
  pending: null,
  draining: false,
  drainPromise: null,
  retryTimer: null,
  retryDelay: 1000,
  error: '',
  status: 'ready',
  listeners: new Set(),
};

function errorText(error) {
  if (error && error.message) return String(error.message);
  return String(error || '未知错误');
}

function cleanOrder(order) {
  if (!Array.isArray(order)) return [];
  return [...new Set(order.map((item) => String(item || '')).filter(Boolean))];
}

function plainClone(value) {
  return JSON.parse(JSON.stringify(value));
}

function canSave() {
  return !!bridge && store.ready && store.enabled && !store.blocked;
}

export function getProjectPath() {
  return store.path;
}

export function getProjectNotice() {
  return store.notice;
}

/** 恢复/损坏提示只让当前进入的界面弹一次，避免两种模式各自重复提示。 */
export function claimProjectNotice() {
  if (store.noticeClaimed || !store.notice) return '';
  store.noticeClaimed = true;
  return store.notice;
}

export function getGraphOrder() {
  return store.graphState.order.slice();
}

function cleanGraphState(graph) {
  if (Array.isArray(graph)) return { order: cleanOrder(graph), blocks: [], legacy: false };
  const source = graph && typeof graph === 'object' ? graph : {};
  const blocks = [];
  if (Array.isArray(source.blocks)) {
    for (const block of source.blocks) {
      const id = String((block && block.id) || '');
      if (!id) continue;
      blocks.push({ id, value: block.value === undefined ? true : plainClone(block.value) });
    }
  }
  return {
    order: cleanOrder(source.order),
    blocks,
    legacy: source.legacy === true,
  };
}

function graphForDisk(graph) {
  return {
    order: cleanOrder(graph.order),
    blocks: graph.blocks.map((block) => ({ id: block.id, value: plainClone(block.value) })),
  };
}

export function getGraphState() {
  return cleanGraphState(store.graphState);
}

export function rememberGraphState(graph) {
  store.graphState = cleanGraphState(graph);
}

export function projectStatus() {
  let kind = 'ready';
  let label = '自动保存已开启';
  let detail = '';
  if (store.blocked) {
    kind = 'blocked';
    label = '自动保存已暂停';
    detail = store.blockedReason || store.notice;
  } else if (!store.enabled) {
    kind = 'off';
    label = '自动保存已关闭';
    detail = '当前修改只保留在这次运行中，不会自动写入或恢复工程。';
  } else if (store.status === 'saving') {
    kind = 'saving';
    label = '正在保存…';
    detail = store.path ? '工程恢复文件：' + store.path : '';
  } else if (store.status === 'error') {
    kind = 'error';
    label = '保存失败，重试中';
    detail = store.error || '写入工程快照失败';
  } else if (store.status === 'saved') {
    kind = 'saved';
    label = '已保存';
    detail = store.path ? '当前工程已写入 ' + store.path : '当前工程已写入恢复文件';
  } else if (store.path) {
    detail = '工程恢复文件：' + store.path;
  }
  return {
    kind,
    label,
    detail,
    savedAt: store.savedAt,
    revision: store.committed,
    path: store.path,
  };
}

function notify() {
  const snapshot = projectStatus();
  store.listeners.forEach((listener) => {
    try {
      listener(snapshot);
    } catch (error) {
      // 状态显示失败不能反过来影响工程保存。
    }
  });
}

export function onProjectStatus(listener) {
  if (typeof listener !== 'function') return function () {};
  store.listeners.add(listener);
  try {
    listener(projectStatus());
  } catch (error) {
    // 忽略界面回调错误。
  }
  return function () {
    store.listeners.delete(listener);
  };
}

function clearRetry() {
  if (store.retryTimer) {
    clearTimeout(store.retryTimer);
    store.retryTimer = null;
  }
}

function scheduleRetry() {
  clearRetry();
  const delay = store.retryDelay;
  store.retryDelay = Math.min(store.retryDelay * 2, 15000);
  store.retryTimer = setTimeout(() => {
    store.retryTimer = null;
    if (!store.pending || !canSave()) return;
    store.status = 'saving';
    notify();
    pump();
  }, delay);
}

function submit(form, graphState) {
  if (!canSave()) return false;
  clearRetry();
  store.revision += 1;
  try {
    store.pending = {
      revision: store.revision,
      project: plainClone({
        form,
        graph: graphForDisk(graphState),
      }),
    };
  } catch (error) {
    // 正常表单都是纯 JSON 数据；真遇到不能编码的值时仍要让用户看见失败。
    store.error = '当前工程无法编码：' + errorText(error);
    store.status = 'error';
    notify();
    return false;
  }
  store.status = 'saving';
  store.error = '';
  notify();
  pump();
  return true;
}

export function saveStandardProject(form, options = {}) {
  // 标准表单改过之后它就是当前事实：图形专有的空值积木不再覆盖表单。
  if (options.preserveGraph !== true) {
    store.graphState = {
      order: store.graphState.order.slice(),
      blocks: [],
      legacy: false,
    };
  }
  return submit(form, store.graphState);
}

export function saveGraphProject(form, graph) {
  store.graphState = cleanGraphState(graph);
  store.graphState.legacy = false;
  return submit(form, store.graphState);
}

function pump() {
  if (store.draining) return store.drainPromise || Promise.resolve();
  if (!canSave()) return Promise.resolve();
  store.draining = true;
  const run = (async () => {
    while (store.pending && canSave()) {
      clearRetry();
      const job = store.pending;
      store.pending = null;
      store.status = 'saving';
      store.error = '';
      notify();
      try {
        const receipt = await bridge.invoke('save_project', {
          revision: job.revision,
          project: job.project,
        });
        if (!receipt || Number(receipt.revision) !== job.revision) {
          throw new Error('后端没有确认本次工程修订');
        }
        if (Number(receipt.revision) > store.committed) {
          store.committed = Number(receipt.revision);
          store.savedAt = Number(receipt.saved_unix) || Math.floor(Date.now() / 1000);
        }
        store.retryDelay = 1000;
        store.error = '';
        if (canSave() && !store.pending && store.revision === job.revision) {
          store.status = 'saved';
          notify();
        }
      } catch (error) {
        if (!canSave()) break;
        store.error = errorText(error);
        store.status = 'error';
        // 期间没有更新的编辑时，保留这一份以相同修订号重试；后端只在真正提交后推进修订号。
        if (!store.pending) {
          store.pending = job;
          scheduleRetry();
          notify();
          break;
        }
        // 已有更新的一份：直接继续提交最新内容，不为旧失败再写一次。
        notify();
      }
    }
  })();
  store.drainPromise = run.finally(() => {
    store.draining = false;
    store.drainPromise = null;
    if (store.pending && canSave() && !store.retryTimer) pump();
  });
  return store.drainPromise;
}

export function setAutoSaveEnabled(enabled) {
  store.enabled = enabled !== false;
  if (!store.enabled) {
    store.pending = null;
    clearRetry();
    store.error = '';
    if (!store.blocked) store.status = 'ready';
    notify();
    return;
  }
  if (store.blocked) {
    notify();
    return;
  }
  if (store.pending) {
    store.status = 'saving';
    notify();
    pump();
  } else if (store.draining) {
    // 关闭自动保存前已发出的写入不能取消；重新开启时它若仍在进行，继续如实显示保存中。
    store.status = 'saving';
    notify();
  } else if (!store.draining) {
    store.status = store.committed > 0 ? 'saved' : 'ready';
    notify();
  }
}

/** 立刻尝试最新快照并等这次写入返回；失败时旧快照仍在磁盘上。 */
export async function flushProject() {
  if (store.retryTimer) {
    const hadPending = !!store.pending;
    clearRetry();
    if (hadPending && canSave()) {
      store.status = 'saving';
      notify();
      await pump();
      return;
    }
  }
  if (store.pending && canSave()) {
    await pump();
    return;
  }
  if (store.draining && store.drainPromise) await store.drainPromise;
}

let closeListenerPromise = null;

function installCloseListener() {
  if (!events || !bridge) return Promise.resolve();
  if (closeListenerPromise) return closeListenerPromise;
  closeListenerPromise = events.listen('project:flush-before-close', async () => {
    try {
      await flushProject();
    } finally {
      try {
        await bridge.invoke('confirm_close');
      } catch (error) {
        // 窗口可能已被超时关闭；已有快照仍由后端原子替换保护。
      }
    }
  }).catch(() => {
    // 监听失败时后端有超时兜底，实时保存仍正常进行。
    closeListenerPromise = null;
  });
  return closeListenerPromise;
}

// 不等到进入某个模式才登记：在环境向导里关闭窗口也要立即放行。
void installCloseListener();

/** 只初始化一次：读取偏好、恢复槽和旧版位置的元数据；是否应用到界面由调用者决定。 */
export function initProjectStore() {
  if (store.initPromise) return store.initPromise;
  store.initPromise = (async () => {
    if (!bridge) {
      store.enabled = false;
      store.ready = true;
      notify();
      return { project: null, state: 'empty', notice: '', blocked: false, path: '' };
    }
    try {
      const config = await bridge.invoke('read_config');
      store.enabled = !config || !config.settings || config.settings.auto_save_last !== false;
    } catch (error) {
      store.enabled = true;
    }
    let loaded;
    try {
      loaded = await bridge.invoke('load_project');
    } catch (error) {
      store.blocked = true;
      store.blockedReason = '读取工程恢复文件失败：' + errorText(error);
      store.notice = store.blockedReason + '。自动保存已暂停，避免覆盖原文件。';
      store.status = 'error';
      store.ready = true;
      notify();
      await installCloseListener();
      return { project: null, state: 'blocked', notice: store.notice, blocked: true, path: '' };
    }
    store.path = loaded.path || '';
    store.notice = loaded.notice || '';
    store.state = loaded.state || 'empty';
    store.blocked = loaded.blocked === true;
    store.ready = true;
    store.blockedReason = store.blocked ? store.notice : '';
    const project = loaded.project || null;
    if (project) {
      store.revision = Number(project.revision) || 0;
      store.committed = store.revision;
      store.savedAt = Number(project.saved_unix) || 0;
      // 关闭自动保存时只能借旧文件起始修订号，不能把旧工程内容带进这次会话。
      store.graphState = store.enabled ? cleanGraphState({
        order: project.graph && project.graph.order,
        blocks: project.graph && project.graph.blocks,
        legacy: Number(project.version) < 2,
      }) : { order: [], blocks: [], legacy: false };
    }
    store.error = '';
    await installCloseListener();
    notify();

    const available = store.enabled && !store.blocked && project;
    let migrated = false;
    if (available && (store.state === 'legacy' || store.state === 'recovered')) {
      // 旧版 last-form 或损坏后的回退配置，只在本次加载完成后迁移到新恢复槽。
      migrated = saveStandardProject(project.form);
    } else if (available) {
      store.status = 'saved';
      notify();
    }
    return {
      project: store.enabled ? project : null,
      state: store.state,
      notice: store.notice,
      blocked: store.blocked,
      path: store.path,
      migrated,
    };
  })();
  return store.initPromise;
}
