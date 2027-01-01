// 壳页面只负责把各视图按顺序装进来，再按“模式选择 → 标准/图形”装配控制器。
// 老的标准模式控制器仍在 js/standard.js 里，功能保持原样；新东西都拆在独立模块中。
import { qs } from './core.js';

const VIEWS = [
  ['wizard', 'views/wizard.html'],
  ['mode', 'views/mode.html'],
  ['standard', 'views/standard.html'],
  ['graph', 'views/graph.html'],
  // 设置面板只有一份，标准模式和图形模式共用；必须排在两个控制器之前装进来
  ['settings', 'views/settings.html'],
  ['overlays', 'views/overlays.html'],
  ['startup-update', 'views/startup-update.html'],
];

async function loadViews() {
  const root = document.getElementById('ui-views');
  for (const [name, url] of VIEWS) {
    const response = await fetch(url);
    if (!response.ok) throw new Error('加载界面片段失败：' + url + ' (' + response.status + ')');
    const html = await response.text();
    const mount = document.createElement('div');
    mount.dataset.view = name;
    mount.innerHTML = html;
    root.appendChild(mount);
  }
}

async function boot() {
  const root = document.getElementById('ui-views');
  try {
    await loadViews();
  } catch (error) {
    root.innerHTML = '<div class="modal-layer"><div class="modal"><h3>界面没有加载起来</h3><p>'
      + String(error && error.message ? error.message : error)
      + '</p></div></div>';
    return;
  }

  // 顺序：模式选择、共享设置面板、图形模式入口先就位，标准模式控制器最后接管旧页面。
  // 设置面板要在两个控制器之前装载：它保留的是标准模式那套控件 id，
  // 两个控制器加载时按 id 绑事件才能都找得到。
  await import('./mode.js');
  await import('./settings.js');
  // 打包目标弹窗要在两个控制器装载之前就位，它们构建前都会来问一句
  const goal = await import('./buildgoal.js');
  goal.initBuildGoal();
  await import('./graph.js');
  await import('./standard.js');
  await import('./startup-update.js');

  // 视图都就位了再问要不要小N，她的开关在设置页里
  const mascot = await import('./mascot.js');
  mascot.initMascot();
}

boot().catch((error) => {
  console.error(error);
  const fallback = qs('.state-fallback');
  if (fallback) fallback.textContent = String(error && error.message ? error.message : error);
});
