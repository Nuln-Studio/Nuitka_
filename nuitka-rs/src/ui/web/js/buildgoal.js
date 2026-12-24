// 极端模式的目标询问：每次点「开始打包」之前拦一下，问这次往哪边压。
//
// 刻意不做「全局默认目标」：体积和启动是互相让路的两件事，
// 上一次选过什么不代表这一次也要，所以每次都得重新点一下。
import { $, qs, qsa, showLayer } from './core.js';
import { forbiddenEnabled } from './forbidden.js';

const GOALS = {
  size: { label: '压体积', note: '本次会以产物体积为第一目标，启动时间可能变长。' },
  speed: { label: '加速度', note: '本次会以启动时间为第一目标，体积基本不动。' },
  balanced: { label: '均衡', note: '本次只做低风险裁剪，体积和启动各让一步。' },
};

let picked = '';
let lastGoal = '';
/** 弹窗开着时的 resolve，同一时间只允许一个。 */
let pending = null;

export function goalLabel(goal) {
  return GOALS[goal] ? GOALS[goal].label : '';
}

export function lastGoalPick() {
  return lastGoal;
}

function paintPick() {
  const start = $('goalStart');
  const note = $('goalNote');
  qsa('#goalGrid .goal-card').forEach((card) => {
    const on = card.dataset.goal === picked;
    card.setAttribute('aria-checked', on ? 'true' : 'false');
  });
  if (start) start.disabled = !picked;
  if (note) {
    note.textContent = picked
      ? GOALS[picked].note
      : '选中后立即开始打包，过程中不会再切换目标。';
  }
}

function finish(result) {
  const resolve = pending;
  pending = null;
  showLayer($('goalLayer'), false);
  if (resolve) resolve(result);
}

/**
 * 极端模式没开就直接放行（active:false）。
 * 返回 { ok, active, goal }：ok=false 表示用户取消，这次别打包。
 */
export function askBuildGoal() {
  if (!forbiddenEnabled()) return Promise.resolve({ ok: true, active: false, goal: '' });
  if (pending) return Promise.resolve({ ok: false, active: true, goal: '' });

  picked = '';
  paintPick();
  showLayer($('goalLayer'), true);
  const first = qs('#goalGrid .goal-card');
  if (first) first.focus();

  return new Promise((resolve) => {
    pending = resolve;
  });
}

export function initBuildGoal() {
  qsa('#goalGrid .goal-card').forEach((card) => {
    card.addEventListener('click', () => {
      picked = card.dataset.goal || '';
      paintPick();
    });
    // 双击等于「选这个并直接开打」，省一次点击
    card.addEventListener('dblclick', () => {
      picked = card.dataset.goal || '';
      paintPick();
      if (picked) confirmPick();
    });
  });

  if ($('goalStart')) $('goalStart').addEventListener('click', confirmPick);
  if ($('goalCancel')) $('goalCancel').addEventListener('click', () => finish({ ok: false, active: true, goal: '' }));
  if ($('goalLayer')) {
    $('goalLayer').addEventListener('click', (event) => {
      if (event.target === $('goalLayer')) finish({ ok: false, active: true, goal: '' });
    });
  }

  document.addEventListener('keydown', (event) => {
    if (event.key !== 'Escape') return;
    const layer = $('goalLayer');
    if (!layer || layer.classList.contains('hidden')) return;
    event.preventDefault();
    finish({ ok: false, active: true, goal: '' });
  });
}

function confirmPick() {
  if (!picked || !pending) return;
  lastGoal = picked;
  finish({ ok: true, active: true, goal: picked });
}
