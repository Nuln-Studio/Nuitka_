// 极端模式：入口 + 风险协议框 + 启用状态。
//
// 确认分三步，缺一步都点不动启用按钮：协议读到底 → 滑块拖到最右 → 点确认。
// 后端负责写 forbidden.ack.json 并校验协议版本/摘要；界面不再伪造本地预览状态。
import { bridge, $, showLayer } from './core.js';

export const AGREEMENT_VERSION = 1;

/** 协议确认句。滑块这一版不再要求粘贴，但写 ack 时仍作为「用户同意的原文」随附。 */
export const CONFIRM_TEXT =
  '我已知悉极端模式的风险，自愿承担由此产生的全部后果，并同意上述全部条款。';

let enabled = false;
/** 协议是否已经读到最底 */
let readDone = false;

function slider() {
  return $('forbidSlider');
}

function paintStatus() {
  const box = $('forbidSwitch');
  const text = $('forbidStatus');
  if (box) box.checked = enabled;
  if (!text) return;
  if (enabled) {
    text.textContent = '已启用 · 协议 v' + AGREEMENT_VERSION + ' · 每次打包都会问目标';
  } else {
    text.textContent = '未启用 · 需要读完风险协议并拉动滑块确认';
  }
}

function setGate(text, kind) {
  const gate = $('forbiddenGate');
  if (!gate) return;
  gate.textContent = text;
  gate.dataset.kind = kind || '';
}

/** 滑块位置、轨道配色、确认按钮可用性，全从这里一处算出来。 */
function paintSlide() {
  const box = $('forbidSlideBox');
  const input = slider();
  const accept = $('forbiddenAccept');
  const label = $('forbidSlideLabel');
  const value = input ? Number(input.value) : 0;
  const unlocked = readDone && value >= 100;

  if (box) {
    box.style.setProperty('--p', String(readDone ? value : 0));
    box.dataset.state = !readDone ? 'locked' : (unlocked ? 'unlocked' : 'armed');
  }
  if (label) {
    if (!readDone) label.textContent = '先把协议读到底';
    else if (unlocked) label.textContent = '已解锁 · 点右侧按钮确认';
    else label.textContent = '按住圆点往右拖到底';
  }
  if (accept) accept.disabled = !unlocked;
}

function resetAgreement() {
  readDone = false;
  const doc = $('forbiddenDoc');
  if (doc) doc.scrollTop = 0;
  const layer = $('forbiddenLayer');
  if (layer) layer.classList.remove('is-igniting');
  const input = slider();
  if (input) {
    input.value = '0';
    input.disabled = true;
  }
  paintSlide();
  setGate('请先滚动阅读到协议底部。', '');
}

function scrollReachedBottom(doc) {
  return doc.scrollTop + doc.clientHeight >= doc.scrollHeight - 8;
}

/** 读完了才放滑块。协议短到不用滚也看得完时直接放行，别让人找不到出口。 */
function armSlider() {
  if (readDone) return;
  readDone = true;
  const input = slider();
  if (input) {
    input.disabled = false;
    input.value = '0';
  }
  paintSlide();
  setGate('已读完协议。按住滑块往右拖到底。', '');
}

export function openAgreement() {
  resetAgreement();
  showLayer($('forbiddenLayer'), true);
  const doc = $('forbiddenDoc');
  if (doc) {
    doc.focus();
    if (doc.scrollHeight <= doc.clientHeight + 4) armSlider();
  }
}

export function closeAgreement() {
  showLayer($('forbiddenLayer'), false);
}

/** 确认那一下的反馈：恶魔脸转两圈、面板红闪一次，肉眼看得见「生效了」。 */
function ignite() {
  const layer = $('forbiddenLayer');
  const box = $('forbidSlideBox');
  if (box) box.dataset.state = 'igniting';
  if (layer) layer.classList.add('is-igniting');
  setGate('已确认。极端模式已启用。', 'ok');
}

async function accept() {
  const button = $('forbiddenAccept');
  const input = slider();
  if (button) button.disabled = true;
  if (input) input.disabled = true;
  try {
    if (!bridge) throw new Error('界面桥接尚未就绪');
    const state = await bridge.invoke('forbidden_accept', {
      payload: { agreement_version: AGREEMENT_VERSION, confirmation: CONFIRM_TEXT },
    });
    if (!state || !state.enabled) throw new Error((state && state.reason) || '后端没有确认启用');
    enabled = true;
  } catch (error) {
    const message = String(error && error.message ? error.message : error);
    enabled = false;
    setGate('启用失败：' + message + '。先回去把协议重读一遍再试。', 'bad');
    if (button) button.disabled = false;
    if (input) input.disabled = false;
    paintStatus();
    return;
  }
  // 动画播完再关，不然那一圈转了个寂寞
  ignite();
  setTimeout(() => {
    closeAgreement();
    paintStatus();
  }, 760);
}

async function revoke() {
  enabled = false;
  paintStatus();
  if (bridge) {
    try {
      await bridge.invoke('forbidden_forget');
    } catch (error) {
      // 后端没清掉就不能假装关了，否则下次打包仍会被当成已启用。
      enabled = true;
      if ($('forbidSwitch')) $('forbidSwitch').checked = true;
      const message = String(error && error.message ? error.message : error);
      setGate('关闭失败：' + message, 'bad');
      paintStatus();
      return;
    }
  }
}

export async function refreshForbiddenState() {
  paintStatus();
  if (!bridge) return;
  try {
    const state = await bridge.invoke('forbidden_state');
    enabled = !!(state && state.enabled);
    if (!enabled && state && state.reason && $('forbidStatus')) {
      $('forbidStatus').textContent = '未启用 · ' + state.reason;
      if ($('forbidSwitch')) $('forbidSwitch').checked = false;
      return;
    }
    paintStatus();
  } catch (error) {
    if ($('forbidStatus')) $('forbidStatus').textContent = '未启用 · 读取风险确认状态失败';
    if ($('forbidSwitch')) $('forbidSwitch').checked = false;
  }
}

export function forbiddenEnabled() {
  return enabled;
}

export function initForbidden() {
  const toggle = $('forbidSwitch');
  if (toggle) {
    toggle.addEventListener('change', () => {
      if (toggle.checked && !enabled) {
        toggle.checked = false;
        openAgreement();
        return;
      }
      if (!toggle.checked && enabled) revoke();
    });
  }

  if ($('forbidRead')) $('forbidRead').addEventListener('click', openAgreement);

  const doc = $('forbiddenDoc');
  if (doc) {
    doc.addEventListener('scroll', () => {
      if (scrollReachedBottom(doc)) armSlider();
    });
  }

  const input = slider();
  if (input) {
    // 原生 range 点哪跳哪，直接在终点按一下就能解锁，太便宜了。
    // 记下按下的位置，判定为「跳点」就把值弹回 0，逼着从左边圆点一路拖过去。
    let jumpBlocked = false;
    input.addEventListener('pointerdown', (event) => {
      if (!readDone) return;
      const rect = input.getBoundingClientRect();
      const ratio = rect.width ? (event.clientX - rect.left) / rect.width : 0;
      jumpBlocked = ratio > 0.4;
    });

    input.addEventListener('input', () => {
      if (!readDone) return;
      if (jumpBlocked) {
        jumpBlocked = false;
        input.value = '0';
        paintSlide();
        setGate('不能直接点终点：按住左边的圆点，一路拖到底。', 'bad');
        return;
      }
      // 差一点到底也算没拖完，逼着真拖到最右
      if (Number(input.value) >= 99) input.value = '100';
      paintSlide();
      if (Number(input.value) >= 100) {
        setGate('已解锁。确认要启用就点右下角的红色按钮。', 'ok');
      } else {
        setGate('还没拖到底，确认按钮不会亮。', '');
      }
    });
    // 松手时没拖到底就提示一下，不停在半路让人误以为已经解锁
    input.addEventListener('change', () => {
      if (!readDone) return;
      if (Number(input.value) < 100) setGate('还没拖到底，确认按钮不会亮。要启用就一路拖到最右。', 'bad');
    });
  }

  if ($('forbiddenCancel')) $('forbiddenCancel').addEventListener('click', closeAgreement);
  if ($('forbiddenAccept')) $('forbiddenAccept').addEventListener('click', accept);
  if ($('forbiddenLayer')) {
    $('forbiddenLayer').addEventListener('click', (event) => {
      if (event.target === $('forbiddenLayer')) closeAgreement();
    });
  }

  document.addEventListener('keydown', (event) => {
    if (event.key !== 'Escape') return;
    const layer = $('forbiddenLayer');
    if (!layer || layer.classList.contains('hidden')) return;
    event.preventDefault();
    closeAgreement();
  });

  paintSlide();
  paintStatus();
  // 启动时就把后端 ack 读回来，这样重启后不用先打开设置页也会弹本次目标。
  void refreshForbiddenState();
}
