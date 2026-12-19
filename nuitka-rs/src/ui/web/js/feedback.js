// 「人民的意见」唯一的一份页面逻辑。标准模式和图形模式都通过 openFeedback
// 打开 overlays.html 里的同一个页面，避免两边样式和行为各自生长。
import { $, bridge, copyText } from './core.js';

const FEEDBACK_MAIL = 'nuln_studio0707@163.com';
const FEEDBACK_MAIL_KEY = 'nuitka.feedback.email';

let active = null;
let bound = false;
let preview = null;
let sentText = '';
let sentDir = '';

function feedbackError(message) {
  const box = $('feedbackError');
  if (!box) return;
  box.textContent = message || '';
  box.classList.toggle('hidden', !message);
  if (message) box.scrollIntoView({ block: 'nearest' });
}

function clearFeedbackError() {
  feedbackError('');
}

function isEmail(value) {
  return /^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(value);
}

function loadFeedbackMail() {
  try {
    const saved = localStorage.getItem(FEEDBACK_MAIL_KEY);
    if (saved && $('feedbackEmail') && !$('feedbackEmail').value) {
      $('feedbackEmail').value = saved;
    }
  } catch (error) {
    // 记不住邮箱不影响发信
  }
}

function rememberFeedbackMail(email) {
  try {
    localStorage.setItem(FEEDBACK_MAIL_KEY, email);
  } catch (error) {
    // 同上
  }
}

function paintFeedbackMeta(data) {
  if (data && data.summary) $('feedbackEnvSummary').textContent = data.summary;
  const hint = $('feedbackPreviewHint');
  if (!hint) return;
  if (!data) {
    hint.textContent = '';
  } else if (data.log_available) {
    hint.textContent = '日志 ' + data.log_total + ' 行，保留 ' + data.log_kept + ' 行';
  } else {
    hint.textContent = '还没有打包日志';
  }
}

async function loadFeedbackPreview(force) {
  if (!bridge) return null;
  if (preview && !force) return preview;
  const context = active && typeof active.getContext === 'function' ? active.getContext() : {};
  const data = await bridge.invoke('feedback_preview', {
    request: { script: context.script || '', out_dir: context.outDir || '' },
  });
  preview = data;
  paintFeedbackMeta(data);
  return data;
}

function renderFeedbackPreview(data) {
  const parts = [];
  if ($('optFeedbackEnv').checked && data.environment) {
    parts.push('【环境信息】\n' + data.environment);
  }
  if (data.log_available) {
    parts.push('【打包日志（已脱敏）】\n' + (data.log || '（这次打包没有可用的日志行）'));
  } else {
    parts.push('【打包日志（已脱敏）】\n还没有打包日志，这次不会附带日志。');
  }
  $('feedbackPreviewBody').textContent = parts.join('\n\n');
  $('feedbackPreviewCaption').textContent = data.log_available
    ? '日志共 ' + data.log_total + ' 行，保留 ' + data.log_kept + ' 行；已保留 INFO / WARN / ERROR，剔除进度等无用输出，并剔除用户名与项目路径。'
    : '日志还没生成，这封信只会带上环境信息。';

  const risks = $('feedbackPreviewRisks');
  risks.textContent = '';
  (data.risks || []).forEach(function (risk) {
    const item = document.createElement('li');
    item.textContent = risk;
    risks.appendChild(item);
  });
  risks.classList.toggle('hidden', !(data.risks || []).length);
}

async function openFeedbackPreview() {
  if (!bridge) return;
  $('feedbackPreviewLayer').classList.remove('hidden');
  $('feedbackPreviewBody').textContent = '正在读取并脱敏日志…';
  $('feedbackPreviewCaption').textContent = '';
  $('feedbackPreviewRisks').classList.add('hidden');
  try {
    const data = await loadFeedbackPreview(true);
    if (data) renderFeedbackPreview(data);
  } catch (error) {
    $('feedbackPreviewBody').textContent =
      '读取日志失败：' + (error && error.message ? error.message : error);
  }
}

function showFeedbackDone(email) {
  $('feedbackDoneNote').textContent = email
    ? '回信会发到 ' + email + '。'
    : '回信会发到您留下的邮箱。';
  $('feedbackDoneLayer').classList.remove('hidden');
  $('feedbackDoneClose').focus();
}

function closeFeedbackDone() {
  $('feedbackDoneLayer').classList.add('hidden');
  $('sendFeedback').focus();
}

async function sendFeedback() {
  if (!bridge) return;
  clearFeedbackError();
  const content = $('feedbackText').value.trim();
  const email = $('feedbackEmail').value.trim();
  if (!content) {
    feedbackError('先写下您的需求，再点发送');
    $('feedbackText').focus();
    return;
  }
  if (!isEmail(email)) {
    feedbackError('请留一个能收到回信的邮箱');
    $('feedbackEmail').focus();
    return;
  }

  const button = $('sendFeedback');
  button.disabled = true;
  $('feedbackStatus').textContent = '正在整理并提交反馈…';
  try {
    const context = active && typeof active.getContext === 'function' ? active.getContext() : {};
    const sent = await bridge.invoke('send_feedback', {
      request: {
        content: content,
        email: email,
        include_env: $('optFeedbackEnv').checked,
        include_log: $('optFeedbackLog').checked,
        script: context.script || '',
        out_dir: context.outDir || '',
      },
    });
    rememberFeedbackMail(email);
    sentText = sent.text || '';
    sentDir = sent.dir || '';
    $('feedbackResult').classList.remove('hidden');
    $('feedbackResultPath').textContent = '完整反馈已存档  ' + sent.path;
    $('feedbackResultPath').title = sent.path;
    $('feedbackResult').scrollIntoView({ block: 'nearest' });
    if (sent.delivered) {
      $('feedbackStatus').textContent = '已提交给 Nuln Studio，感谢反馈。';
      showFeedbackDone(email);
    } else {
      const detail = sent.detail ? '提交失败：' + sent.detail + '。' : '提交失败，可能是网络不通。';
      $('feedbackStatus').textContent = detail + '完整内容已存档，可复制或手动发邮件。';
      feedbackError('没能提交到反馈接口；完整内容已存档，可点「复制全文」手动提交。');
    }
  } catch (error) {
    $('feedbackStatus').textContent = '反馈没发出去，详细信息见 nuitka-rs.log。';
    feedbackError(String(error && error.message ? error.message : error));
  }
  button.disabled = false;
}

function resetFeedback() {
  clearFeedbackError();
  preview = null;
  sentText = '';
  sentDir = '';
  $('feedbackResult').classList.add('hidden');
  $('feedbackStatus').textContent = '反馈会通过 HTTPS 提交，并附上脱敏后的环境与日志副本。';
  $('feedbackEnvSummary').textContent = '正在读取环境信息…';
  $('feedbackPreviewHint').textContent = '';
}

function closeFeedback() {
  const overlay = $('feedbackOverlay');
  if (!overlay || overlay.classList.contains('hidden')) return;
  overlay.classList.add('hidden');
  const callback = active && typeof active.onBack === 'function' ? active.onBack : null;
  active = null;
  if (callback) callback();
}

function bindFeedback() {
  if (bound) return;
  bound = true;

  $('feedbackBack').addEventListener('click', closeFeedback);
  $('previewFeedbackLog').addEventListener('click', openFeedbackPreview);
  $('closeFeedbackPreview').addEventListener('click', function () {
    $('feedbackPreviewLayer').classList.add('hidden');
  });
  $('feedbackPreviewLayer').addEventListener('click', function (event) {
    if (event.target === $('feedbackPreviewLayer')) {
      $('feedbackPreviewLayer').classList.add('hidden');
    }
  });
  $('sendFeedback').addEventListener('click', sendFeedback);

  $('copyFeedbackPreview').addEventListener('click', async function () {
    const copied = await copyText($('feedbackPreviewBody').textContent || '');
    $('feedbackStatus').textContent = copied ? '预览内容已复制到剪贴板。' : '复制失败，请手动选择文本。';
  });

  $('copyFeedback').addEventListener('click', async function () {
    const copied = await copyText(sentText);
    $('feedbackStatus').textContent = copied ? '反馈全文已复制到剪贴板。' : '复制失败，请打开存档文件复制。';
  });

  $('openFeedbackDir').addEventListener('click', async function () {
    if (!sentDir) return;
    try {
      await bridge.invoke('open_path', { path: sentDir });
    } catch (error) {
      feedbackError('打不开存档目录：' + String(error && error.message ? error.message : error));
    }
  });

  $('openFeedbackMail').addEventListener('click', async function () {
    if (!bridge) return;
    try {
      await bridge.invoke('open_feedback_mail');
      $('feedbackStatus').textContent = '已打开邮件客户端，收件人填的是 ' + FEEDBACK_MAIL + '。';
    } catch (error) {
      $('feedbackStatus').textContent = '打不开邮件客户端，请手动发到 ' + FEEDBACK_MAIL + '。';
    }
  });

  $('feedbackText').addEventListener('input', clearFeedbackError);
  $('feedbackEmail').addEventListener('input', clearFeedbackError);

  $('feedbackDoneClose').addEventListener('click', closeFeedbackDone);
  $('feedbackDoneLayer').addEventListener('click', function (event) {
    if (event.target === $('feedbackDoneLayer')) closeFeedbackDone();
  });

  document.addEventListener('keydown', function (event) {
    if (event.key !== 'Escape') return;
    if (!$('feedbackOverlay') || $('feedbackOverlay').classList.contains('hidden')) return;
    if (!$('feedbackDoneLayer').classList.contains('hidden')) {
      closeFeedbackDone();
      return;
    }
    if (!$('feedbackPreviewLayer').classList.contains('hidden')) {
      $('feedbackPreviewLayer').classList.add('hidden');
      return;
    }
    event.preventDefault();
    closeFeedback();
  });
}

/**
 * 打开同一张「人民的意见」页面。
 * options.getContext 返回 { script, outDir }，点击返回时若提供 onBack 会继续调用。
 */
export function openFeedback(options) {
  bindFeedback();
  const config = options || {};
  active = {
    getContext: typeof config.getContext === 'function' ? config.getContext : function () { return {}; },
    onBack: typeof config.onBack === 'function' ? config.onBack : null,
  };
  loadFeedbackMail();
  resetFeedback();

  $('feedbackOverlay').classList.remove('hidden');
  loadFeedbackPreview(false).catch(function () {
    $('feedbackEnvSummary').textContent = '环境信息读取失败';
    $('feedbackPreviewHint').textContent = '';
  });
  if ($('feedbackText')) $('feedbackText').focus();
}

export { closeFeedback };
