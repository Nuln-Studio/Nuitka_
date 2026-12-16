// 新模块共用的 Tauri 桥接与少量纯工具函数；标准模式的老逻辑仍管自己那一摊，互不抢 DOM。
export const bridge = window.__TAURI__ && window.__TAURI__.core;
export const events = window.__TAURI__ && window.__TAURI__.event;
export const appWindow = window.__TAURI__ && window.__TAURI__.window
  ? window.__TAURI__.window.getCurrentWindow()
  : null;

export const $ = (id) => document.getElementById(id);
export const qs = (selector, root = document) => root.querySelector(selector);
export const qsa = (selector, root = document) => Array.from(root.querySelectorAll(selector));

export function escapeHtml(value) {
  return String(value == null ? '' : value)
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');
}

export function baseName(path) {
  const parts = String(path || '').split(/[\\/]/);
  return parts[parts.length - 1] || path || '';
}

export async function copyText(text) {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch (error) {
    const area = document.createElement('textarea');
    area.value = text;
    area.style.position = 'fixed';
    area.style.opacity = '0';
    document.body.appendChild(area);
    area.select();
    const copied = document.execCommand('copy');
    document.body.removeChild(area);
    return copied;
  }
}

/** 和 Rust 端 extra_tokens 相同的规则：双引号里的空格算一个参数。 */
export function splitArgs(text) {
  const tokens = [];
  let current = '';
  let inQuotes = false;
  let started = false;
  for (const ch of String(text || '')) {
    if (ch === '"') {
      inQuotes = !inQuotes;
      started = true;
    } else if (/\s/.test(ch) && !inQuotes) {
      if (started) {
        tokens.push(current);
        current = '';
        started = false;
      }
    } else {
      current += ch;
      started = true;
    }
  }
  if (started) tokens.push(current);
  return tokens;
}

export function debounce(fn, delay) {
  let timer = null;
  return function (...args) {
    if (timer) clearTimeout(timer);
    timer = setTimeout(() => {
      timer = null;
      fn.apply(this, args);
    }, delay);
  };
}

export function showLayer(element, visible) {
  if (element) element.classList.toggle('hidden', !visible);
}
