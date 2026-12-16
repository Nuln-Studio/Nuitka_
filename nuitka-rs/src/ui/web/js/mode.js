// 检查环境后、进入主界面前的选择页。它不放大窗口，模式和标准都挤在这个小窗里选。
import { bridge, $, showLayer } from './core.js';

function showChooser() {
  showLayer($('wizard'), false);
  showLayer($('modeChooser'), true);
  const first = $('modeGraph') || $('modeStandard');
  if (first) setTimeout(() => first.focus(), 0);
}

function backToWizard() {
  showLayer($('modeChooser'), false);
  showLayer($('wizard'), true);
}

function chooseStandard() {
  showLayer($('modeChooser'), false);
  const api = window.__nuitkaStandard;
  if (api && typeof api.enterStandard === 'function') {
    api.enterStandard();
  }
}

function chooseGraph() {
  showLayer($('modeChooser'), false);
  const graph = window.NuitkaGraph;
  if (graph && typeof graph.enterFromChooser === 'function') {
    graph.enterFromChooser();
  }
}

$('modeStandard').addEventListener('click', chooseStandard);
$('modeGraph').addEventListener('click', chooseGraph);
$('modeBack').addEventListener('click', backToWizard);

document.addEventListener('keydown', (event) => {
  if (event.key !== 'Escape') return;
  if ($('modeChooser').classList.contains('hidden')) return;
  event.preventDefault();
  backToWizard();
});

window.NuitkaMode = {
  showChooser,
  backToWizard,
};
