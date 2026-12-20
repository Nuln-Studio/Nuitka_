// 小N 常驻在主界面窗口下沿：平时打盹，打包结束说句话，点她会回嘴。
// 只在标准/图形主界面露面，向导和模式选择页不打扰；开关落在「设置 → 行为开关」。

import { festivalLine } from './mascot-dates.js';

const KEY = 'nuitka.xiaon';
const REACT_MS = 8000;
const CLICK_LOCK_MS = 4000;
const CLICK_CHAIN_MS = 2500;
const WAIT_MS = 300;
const WAIT_LIMIT_MS = 30000;
const MODAL_IDS = ['modalLayer', 'graphModalLayer'];
// 摸头：悬停这么久就当是顺毛，再停一会儿说句舒服的
const PAT_MS = 1500;
const PAT_TALK_MS = 3600;
const PAT_REST_MS = 4000;

const POSES = {
  idle: 'mascot/xiaon-lounge-idle.webp',
  win: 'mascot/xiaon-lounge.webp',
  sad: 'mascot/xiaon-lounge-sad.webp',
  angry: 'mascot/xiaon-lounge-angry.webp',
};

// 台词：同一档里有几句轮着说，别每次都同一句
const LINES = {
  win: ['干得不错嘛', '稳了，拿去用吧', '这波我给满分', '又成一个，记本子上了', '这个 exe 挺精神的'],
  sad: ['哎呀~别灰心', '这次算环境赢了', '再来一次，我陪你', '报错我看见了，不怪你', '先喝口水，等下再战'],
};

// 点她时按次数换三级语气：先敷衍、再犯困、最后急眼
const CLICKS = [
  {
    pose: 'win',
    lines: ['又戳我。', '干嘛，我忙着呢', '要打包哪个脚本？', '摸头也没用，去干活', '我免费的，你知道吧', '你不会不知道，我是狐娘吧，可不是男生哦'],
  },
  {
    pose: 'idle',
    lines: ['困……让我再睡会儿', '我睡着了，有事留言', '半梦半醒中，说话', '再戳我可就真睡了'],
  },
  {
    pose: 'angry',
    lines: ['再点要收费了。', '手不想要了是吧', '十块一下，扫码。', '点够了没有，我在生气'],
  },
];

// 被顺毛之后她才肯说的那几句
const PAT_LINES = ['顺毛真舒服', '呼噜呼噜……', '再摸一会儿也行', '头发要乱了，轻点', '耳朵可以，别揪尾巴'];

// 每次开机先打招呼，按时间挑一句；节日优先
const HELLO = [
  { to: 5, lines: ['这个点还开着？我陪你熬', '夜班搭子就位', '早点睡，包明天再跑'] },
  { to: 9, lines: ['早上好，又见面啦', '早啊，今天打包点什么', '早饭吃了没，别空腹开工'] },
  { to: 11, lines: ['上午好，又见面啦', '上午状态最好，冲'] },
  { to: 13, lines: ['中午好，又见面啦', '该吃饭了，别又泡面', '午休十分钟，效率翻倍'] },
  { to: 17, lines: ['下午好，又见面啦', '下午犯困，站起来走两步', '茶续上了吗'] },
  { to: 22, lines: ['晚上好，又见面啦', '这个点还在跑包，佩服', '晚饭别对付'] },
  { to: 24, lines: ['这么晚还开着？我陪你', '夜班搭子就位', '早点睡，包明天再跑'] },
];

// 第一次露面（新装，或者之前选了“暂时不用”又从设置里打开）
const INTRO = '你好~我是小N，工作顺利呦';
const MET_KEY = 'nuitka.xiaon.met';

// 开工吉签：打包一开始她就抽一签，纯玩梗
const FORTUNES = [
  '今日宜打包，忌改需求',
  '抽到上上签，一次过',
  '卦象不错，编译器会配合的',
  '宜提交，忌手抖删文件',
  '签文：稳，别慌，等你',
  '看了，今天走的是顺风卦',
];

// 等太久了她替你说两句，90 秒后才开嘴，之后每 60 秒最多一次
const SNARK = [
  '这包有点大啊',
  '我替你数羊，你是数进度条',
  '还在编，我盯着呢',
  '这条路怎么走这么久',
  '要不要先泡杯茶',
];
const SNARK_FIRST_MS = 90000;
const SNARK_EVERY_MS = 60000;

let host = null;
let img = null;
let bubble = null;
let reactTimer = 0;
let waitTimer = 0;
let lockTimer = 0;
let chainTimer = 0;
let clickStep = 0;
let locked = false;
let streak = 0;
let streakTimer = 0;
let rafId = 0;
let patting = false;
let patTimer = 0;
let patTalkTimer = 0;
// 启动后只打一次招呼；露头之前先记着，别在向导页抢话
let greeted = false;
let greetTimer = 0;
let buildTimer = 0;
let buildElapsed = 0;
let snarkAt = 0;
// 彩蛋期间她硬要露头：这条时间线里视图同步不许把她收回去
let forced = false;
// 彩蛋说得正起劲时她不被开关收走
let pinned = false;

function stored() {
  try {
    return localStorage.getItem(KEY);
  } catch (error) {
    return 'off';
  }
}

export function isMascotOn() {
  return stored() !== 'off';
}

function modalOpen() {
  for (const id of MODAL_IDS) {
    const layer = document.getElementById(id);
    if (layer && !layer.classList.contains('hidden')) return true;
  }
  return false;
}

function node(id) {
  return document.getElementById(id);
}

function shown(el) {
  return el && !el.classList.contains('hidden');
}

/* 向导、模式选择页不露面；标准主界面和图形模式才算主界面 */
function onMain() {
  if (shown(node('wizard'))) return false;
  if (shown(node('modeChooser'))) return false;
  return shown(node('main')) || shown(node('graphRoot'));
}

/* 标准模式底部有按钮栏，她坐在栏的上沿，不压按钮；量不到就按设计稿的 58px */
function lift() {
  if (!shown(node('main'))) return 0;
  for (const bar of document.querySelectorAll('#main .footerbar')) {
    if (bar.getClientRects().length) return bar.offsetHeight;
  }
  return 58;
}

function ensureHost() {
  if (host && host.isConnected) return host;
  host = document.createElement('div');
  host.className = 'mascot-lounge';
  bubble = document.createElement('div');
  bubble.className = 'mascot-bubble';
  img = document.createElement('img');
  img.alt = '小N';
  img.draggable = false;
  host.appendChild(bubble);
  host.appendChild(img);
  document.body.appendChild(host);
  img.addEventListener('click', poke);
  img.addEventListener('mouseenter', patStart);
  img.addEventListener('mouseleave', patEnd);
  return host;
}

/* ---------------- 开场招呼 ---------------- */

function metaShown() {
  try {
    return localStorage.getItem(MET_KEY) === 'on';
  } catch (error) {
    // 存不进去就别反复问好，当她已经露过面
    return true;
  }
}

function markShown() {
  try {
    localStorage.setItem(MET_KEY, 'on');
  } catch (error) {
    /* 隐私模式写不进去也没关系 */
  }
}

function helloLine(now) {
  const hour = now.getHours();
  for (const slot of HELLO) {
    if (hour < slot.to) return pick(slot.lines);
  }
  return pick(HELLO[HELLO.length - 1].lines);
}

function greetLine() {
  const now = new Date();
  if (!metaShown()) {
    markShown();
    return INTRO;
  }
  return festivalLine(now) || helloLine(now);
}

/* 一次启动只打招呼一次；她还没露头就先不吭声 */
function maybeGreet() {
  if (greeted) return;
  if (!host || !host.classList.contains('is-up')) return;
  if (patting || locked || pinned || modalOpen()) return;
  greeted = true;
  const line = greetLine();
  greetTimer = window.setTimeout(function () {
    if (!isMascotOn() || !onMain()) return;
    reaction('win', line, 5600);
  }, 700);
}

/* ---------------- 打包阶段的陪伴 ---------------- */

function stopSnark() {
  clearInterval(buildTimer);
  buildTimer = 0;
  buildElapsed = 0;
  snarkAt = 0;
}

/**
 * 开始打包时调用：先抽一签，然后每 60 秒最多嘟囔一次。
 */
export function buildStarted() {
  stopSnark();
  clearTimeout(greetTimer); // 开场问候还没冒出来就被开工签顶掉了
  greeted = true; // 开工签顶掉开机问候，别两句抢着说
  if (!isMascotOn() || !onMain()) return;
  reaction('win', pick(FORTUNES), 5000);
  buildTimer = window.setInterval(function () {
    buildElapsed += 1000;
    if (buildElapsed < SNARK_FIRST_MS) return;
    if (buildElapsed - snarkAt < SNARK_EVERY_MS) return;
    snarkAt = buildElapsed;
    if (patting || pinned || modalOpen()) return;
    reaction('idle', pick(SNARK), 4200);
  }, 1000);
}

/**
 * 打包结束（成功/失败/中断）时调用，把计时停掉。
 */
export function buildFinished() {
  stopSnark();
}

/* ---------------- 成功时的星星 ---------------- */

function sparkle() {
  if (!host) return;
  for (const old of host.querySelectorAll('.mascot-spark')) old.remove();
  const spots = [
    { x: '0%', y: '34%', d: '0ms' },
    { x: '10%', y: '58%', d: '80ms' },
    { x: '0%', y: '78%', d: '150ms' },
    { x: '88%', y: '56%', d: '210ms' },
  ];
  for (const spot of spots) {
    const dot = document.createElement('i');
    dot.className = 'mascot-spark';
    dot.style.setProperty('--x', spot.x);
    dot.style.setProperty('--y', spot.y);
    dot.style.setProperty('--d', spot.d);
    host.appendChild(dot);
    window.setTimeout(function () {
      dot.remove();
    }, 1500);
  }
}

/* ---------------- 摸头 ---------------- */

function patStart() {
  if (!host || !host.classList.contains('is-up')) return;
  // 她嘴里有台词（气泡挂在上面）时不给摸，等回到打盹再摸
  if (host.dataset.mood) return;
  if (patting || pinned || locked || modalOpen()) return;
  clearTimeout(patTimer);
  patTimer = window.setTimeout(enterPat, PAT_MS);
}

function enterPat() {
  if (!host || !host.classList.contains('is-up') || patting) return;
  if (host.dataset.mood) return; // 这 1.5 秒里她说话了，就别摸了
  patting = true;
  clearTimeout(reactTimer);
  clearInterval(waitTimer);
  img.src = POSES.idle;
  img.classList.add('is-pat');
  delete host.dataset.mood;
  bubble.textContent = '';
  patTalkTimer = window.setTimeout(function () {
    if (!patting) return;
    bubble.textContent = pick(PAT_LINES);
    host.dataset.mood = 'idle';
    // 顺毛台词说完就收工，手还停在上面也不一直挂着气泡
    patTimer = window.setTimeout(patEnd, PAT_REST_MS);
  }, PAT_TALK_MS);
  // 顺手把她托起来一点，别被窗口边缘裁掉耳朵
  seat(host, lift());
}

function patEnd() {
  clearTimeout(patTimer);
  clearTimeout(patTalkTimer);
  if (!patting) return;
  patting = false;
  if (img) img.classList.remove('is-pat');
  if (!host) return;
  delete host.dataset.mood;
  bubble.textContent = '';
  if (!isMascotOn() || !onMain() || modalOpen()) {
    vanish();
    return;
  }
  paint('idle');
  up(host);
}

function pick(list) {
  return list[Math.floor(Math.random() * list.length)];
}

function paint(pose, line) {
  const el = ensureHost();
  if (img.getAttribute('src') !== POSES[pose]) img.src = POSES[pose];
  const pool = LINES[pose];
  const text = line || (pool ? pick(pool) : '');
  bubble.textContent = text;
  if (text) el.dataset.mood = pose;
  else delete el.dataset.mood;
  return el;
}

function up(el) {
  el.classList.remove('is-up');
  void el.offsetHeight;
  el.classList.add('is-up');
}

/* 她站在页脚上沿：bottom 抬到页脚高度，同时把这段抬升记进 --lift。
   收回去的位移要连这段一起算，否则窗口底部会留一条比页脚还高的身子。 */
function seat(el, h) {
  el.style.bottom = h + 'px';
  el.style.setProperty('--lift', h + 'px');
}

function showIdle() {
  clearTimeout(reactTimer);
  clearInterval(waitTimer);
  const el = paint('idle');
  seat(el, lift());
  up(el);
  maybeGreet();
}

function vanish() {
  clearTimeout(reactTimer);
  clearInterval(waitTimer);
  clearTimeout(patTimer);
  clearTimeout(patTalkTimer);
  patting = false;
  if (host) {
    host.classList.remove('is-up');
    delete host.dataset.mood;
    if (img) img.classList.remove('is-pat');
  }
}

function reaction(pose, line, hold) {
  // 她开口说话时先撒开摸头的手，别一边顺毛一边演讲
  if (patting) {
    clearTimeout(patTalkTimer);
      patting = false;
    if (img) img.classList.remove('is-pat');
  }
  const el = paint(pose, line);
  seat(el, lift());
  up(el);
  clearTimeout(reactTimer);
  reactTimer = window.setTimeout(function () {
    if (isMascotOn() && onMain()) paint('idle');
    else vanish();
  }, hold || REACT_MS);
}

/* 点她：第 1 下敷衍，第 2 下犯困，第 3 下急眼，之后锁 4 秒 */
function poke(event) {
  if (locked) return;
  event.stopPropagation();
  // 正在被顺毛的时候点她，就先把手撒开，别一边摸一边戳
  if (patting) {
    clearTimeout(patTalkTimer);
      patting = false;
    if (img) img.classList.remove('is-pat');
    if (host) delete host.dataset.mood;
  }
  const step = CLICKS[Math.min(clickStep, CLICKS.length - 1)];
  const line = step.lines[Math.floor(Math.random() * step.lines.length)];
  reaction(step.pose, line, 3500);
  clickStep += 1;
  clearTimeout(chainTimer);
  if (clickStep >= CLICKS.length) {
    locked = true;
    lockTimer = window.setTimeout(function () {
      locked = false;
      clickStep = 0;
    }, CLICK_LOCK_MS);
  } else {
    chainTimer = window.setTimeout(function () {
      clickStep = 0;
    }, CLICK_CHAIN_MS);
  }
}

/* 设置里连点开关十下，她直接急眼——钉在屏幕上说完，不跟着开关缩回去 */
function flipOut() {
  clearTimeout(reactTimer);
  clearInterval(waitTimer);
  forced = true;
  pinned = true;
  reaction('angry', '开关按十次了，我头都晕了', 6000);
  window.setTimeout(function () {
    forced = false;
    pinned = false;
    sync();
  }, 6200);
}

function ask() {
  if (document.querySelector('.mascot-ask')) return;
  const box = document.createElement('div');
  box.className = 'mascot-ask';
  box.innerHTML = ''
    + '<div class="mascot-ask-card" role="dialog" aria-labelledby="mascotAskTitle">'
    + '  <div class="mascot-ask-face"><img src="' + POSES.win + '" alt=""></div>'
    + '  <div class="mascot-ask-body">'
    + '    <h3 id="mascotAskTitle">让小N 趴在窗口上吗？</h3>'
    + '    <p>这是团队的吉祥物，不影响您的任何操作或使用，亦不影响所有功能，若误触仍可在设置里进行更改。</p>'
    + '    <div class="mascot-ask-actions">'
    + '      <button type="button" class="btn primary small" data-act="on">好啊，趴着吧</button>'
    + '      <button type="button" class="btn secondary small" data-act="off">暂时不用</button>'
    + '    </div>'
    + '  </div>'
    + '</div>';
  document.body.appendChild(box);
  box.addEventListener('click', function (event) {
    const act = event.target.closest('[data-act]');
    if (!act) return;
    setMascotOn(act.dataset.act === 'on');
    box.remove();
    sync();
  });
}

/* 主界面切换、窗口尺寸变化都重算一次：该露面还是该躲回去 */
function sync() {
  if (pinned || forced) {
    if (host) {
      host.classList.add('is-up');
      seat(host, lift());
    }
    return;
  }
  if (!isMascotOn() || !onMain()) {
    vanish();
    return;
  }
  if (modalOpen()) {
    if (host) host.classList.remove('is-up');
    return;
  }
  if (host && host.classList.contains('is-up')) {
    seat(host, lift());
    return;
  }
  showIdle();
}

function scheduleSync() {
  if (rafId) return;
  rafId = window.requestAnimationFrame(function () {
    rafId = 0;
    sync();
  });
}

function watchViews() {
  const targets = ['wizard', 'modeChooser', 'main', 'graphRoot']
    .map(node)
    .filter(Boolean);
  const observer = new MutationObserver(scheduleSync);
  for (const target of targets) {
    observer.observe(target, { attributes: true, attributeFilter: ['class'] });
  }
  const main = node('main');
  if (main) observer.observe(main, { attributes: true, attributeFilter: ['class'], subtree: true });
  window.addEventListener('resize', scheduleSync);
}

/**
 * 启动时调用：按记忆决定她出不出现，第一次启动先问一句。
 */
export function initMascot() {
  watchViews();
  const value = stored();
  if (value === 'on') sync();
  else if (value === null) ask();
}

/**
 * 设置页开关调用：记住偏好并立刻生效。
 */
export function setMascotOn(on) {
  try {
    localStorage.setItem(KEY, on ? 'on' : 'off');
  } catch (error) {
    /* 隐私模式写不进去也没关系，这次照样生效 */
  }
  for (const id of ['optMascot', 'gOptMascot']) {
    const box = node(id);
    if (box) box.checked = on;
  }

  // 连点十次开关就急眼，这是彩蛋
  streak += 1;
  clearTimeout(streakTimer);
  streakTimer = window.setTimeout(function () { streak = 0; }, 6000);
  if (streak >= 10) {
    streak = 0;
    clearTimeout(streakTimer);
    flipOut();
    return;
  }

  forced = false;
  if (pinned) return;
  if (on) sync();
  else vanish();
}

/**
 * 打包结束后调用，有弹窗就等关掉再露表情，最多等 30 秒。
 * @param {'win'|'sad'} mood win 得意 + 夸一句，sad 掉眼泪 + 安慰
 */
export function celebrate(mood) {
  if (!isMascotOn() || !onMain()) return;
  const pose = mood === 'sad' ? 'sad' : 'win';
  const cheer = function () {
    reaction(pose);
    if (pose === 'win') sparkle();
  };
  clearInterval(waitTimer);
  clearTimeout(reactTimer);
  if (!modalOpen()) {
    cheer();
    return;
  }
  let waited = 0;
  waitTimer = window.setInterval(function () {
    waited += WAIT_MS;
    if (!modalOpen()) {
      clearInterval(waitTimer);
      cheer();
      return;
    }
    if (waited >= WAIT_LIMIT_MS) clearInterval(waitTimer);
  }, WAIT_MS);
}

export function hideMascot() {
  vanish();
}
