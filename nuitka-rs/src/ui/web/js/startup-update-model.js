// 启动自动检查更新的纯结果整理，不碰 DOM，方便单独测试。

export const STARTUP_UPDATE_AUTO_ENTER_SECONDS = 5;

function errorText(error) {
  if (!error) return '未知错误';
  if (typeof error === 'string') return error;
  return error.message || JSON.stringify(error);
}

function currentKindLabel(result) {
  const label = String(result && result.current_kind_label || '').trim();
  if (label) return label;
  switch (result && result.current_kind) {
    case 'release': return 'tag 发布版';
    case 'self-compiled': return '自编译版';
    case 'unknown': return '未收录版本';
    default: return '';
  }
}

/**
 * 把 check_updates 的返回值（或错误）整理成启动窗口要显示的状态。
 * - 有新版本：提示前往 GitHub Releases，不自动进入，由用户决定。
 * - 没有新版本 / 检查失败：显示 5 秒倒计时，并保留“直接进入”。
 */
export function startupUpdateOutcome(result, error) {
  const current = String(result && result.current_version || '');
  const latest = String(result && result.latest_version || '');
  const target = String(result && result.target_version || latest);
  const kind = currentKindLabel(result);
  const currentText = current ? (kind ? kind + ' v' + current : '版本 v' + current) : '';
  const currentLead = current ? (kind ? '当前为' + currentText : '当前' + currentText) : '';

  if (error) {
    return {
      kind: 'error',
      title: '检查更新失败',
      message: '检查更新失败，将于 ' + STARTUP_UPDATE_AUTO_ENTER_SECONDS + ' 秒后自动进入主界面。',
      detail: errorText(error),
      autoEnter: true,
      releases: false,
    };
  }

  if (result && result.update_available) {
    return {
      kind: 'update',
      title: '发现新版本',
      message: currentLead && target
        ? currentLead + '，发现新版本 v' + target + '。建议前往 GitHub Releases 下载更新。'
        : '建议前往 GitHub Releases 下载新版本。',
      detail: currentText && target ? '当前' + currentText + ' · 目标版本 v' + target : '',
      autoEnter: false,
      releases: true,
    };
  }

  let detail = '';
  if (currentText && target && current !== target) {
    detail = '当前' + currentText + ' 比该通道最新版本 v' + target + ' 还新，可能使用的是开发版。';
  } else if (current) {
    detail = '当前' + currentText + ' 已是该通道最新版本。';
  }
  return {
    kind: 'none',
    title: '未发现新版本',
    message: '未发现新版本，将于 ' + STARTUP_UPDATE_AUTO_ENTER_SECONDS + ' 秒后自动进入主界面。',
    detail,
    autoEnter: true,
    releases: false,
  };
}

export function startupUpdateCountdownMessage(remaining) {
  const seconds = Math.max(0, Number(remaining) || 0);
  return '未发现新版本，将于 ' + seconds + ' 秒后自动进入主界面。';
}

export function startupUpdateErrorCountdownMessage(remaining) {
  const seconds = Math.max(0, Number(remaining) || 0);
  return '检查更新失败，将于 ' + seconds + ' 秒后自动进入主界面。';
}
