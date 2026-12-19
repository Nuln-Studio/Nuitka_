// 复制命令的语法选择弹窗：标准模式与图形模式共用，剪贴板写入走 core.copyText。
import { $, qsa, copyText } from './core.js';

export const COPY_SYNTAX_NATIVE = 'native';
export const COPY_SYNTAX_PLUS = 'plus';

export function normalizeCopySyntax(value) {
  return value === COPY_SYNTAX_PLUS ? COPY_SYNTAX_PLUS : COPY_SYNTAX_NATIVE;
}

export function copySyntaxName(syntax) {
  return normalizeCopySyntax(syntax) === COPY_SYNTAX_PLUS ? 'Nuitka++' : 'Nuitka 原生';
}

let session = null;
let bound = false;

function setBusy(busy) {
  qsa('.copy-syntax-option').forEach((button) => { button.disabled = busy; });
  $('copySyntaxCancel').disabled = busy;
}

function showError(message) {
  const box = $('copySyntaxError');
  if (!box) return;
  box.textContent = message || '';
  box.classList.toggle('hidden', !message);
}

function finish(result) {
  const active = session;
  if (!active) return;
  session = null;
  $('copySyntaxLayer').classList.add('hidden');
  setBusy(false);
  if (active.previousFocus && typeof active.previousFocus.focus === 'function') {
    active.previousFocus.focus();
  }
  active.resolve(result);
}

function cancel() {
  if (!session || session.busy) return;
  finish(null);
}

async function chooseOption(syntax) {
  const active = session;
  if (!active || active.busy) return;
  active.busy = true;
  setBusy(true);
  showError('');
  try {
    const text = await active.commandFor(syntax);
    if (session !== active) return;
    if (typeof text !== 'string' || !text.trim()) {
      throw new Error('当前配置还没有可复制的命令。');
    }
    const copied = await copyText(text);
    if (session !== active) return;
    if (!copied) throw new Error('写入剪贴板失败，请重试。');
    finish({ syntax: normalizeCopySyntax(syntax) });
  } catch (error) {
    if (session !== active) return;
    active.busy = false;
    setBusy(false);
    showError(String(error && error.message ? error.message : error));
  }
}

function bind() {
  if (bound) return;
  bound = true;
  qsa('.copy-syntax-option').forEach((button) => {
    button.addEventListener('click', () => chooseOption(button.dataset.syntax));
  });
  $('copySyntaxCancel').addEventListener('click', cancel);
  $('copySyntaxLayer').addEventListener('click', (event) => {
    if (event.target === $('copySyntaxLayer')) cancel();
  });
  document.addEventListener('keydown', (event) => {
    if (event.key === 'Escape' && session) {
      event.preventDefault();
      cancel();
    }
  });
}

/**
 * 打开语法选择弹窗；选中并成功复制后解析成 { syntax }，取消则解析 null。
 * commandFor 返回要复制的文本（同步或异步均可），本模块负责写入剪贴板并反馈错误。
 */
export function chooseCopySyntax(options) {
  bind();
  const current = normalizeCopySyntax(options && options.current);
  if (session) return Promise.resolve(null);
  return new Promise((resolve) => {
    session = {
      busy: false,
      resolve,
      commandFor: options.commandFor,
      previousFocus: document.activeElement,
    };
    showError('');
    setBusy(false);
    qsa('.copy-syntax-option').forEach((button) => {
      const selected = button.dataset.syntax === current;
      button.classList.toggle('is-current', selected);
      button.setAttribute('aria-pressed', selected ? 'true' : 'false');
      button.querySelector('.copy-syntax-current').classList.toggle('hidden', !selected);
    });
    $('copySyntaxLayer').classList.remove('hidden');
    const focused = qsa('.copy-syntax-option').find((button) => button.dataset.syntax === current);
    if (focused) focused.focus();
  });
}
