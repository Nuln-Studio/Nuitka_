// 启动自动检查更新的纯结果整理，不碰 DOM，方便单独测试。

export const STARTUP_UPDATE_AUTO_ENTER_SECONDS = 5;

function errorText(error) {
  if (!error) return '未知错误';
  if (typeof error === 'string') return error;
  return error.message || JSON.stringify(error);
}

/**
 * 把 check_updates 的返回值（或错误）整理成启动窗口要显示的状态。
 * - 有新版本：提示前往 GitHub Releases，不自动进入，由用户决定。
 * - 没有新版本 / 检查失败：显示 5 秒倒计时，并保留“直接进入”。
 */
export function startupUpdateOutcome(result, error) {
  const current = String(result && result.current_version || '');
  const latest = String(result && result.latest_version || '');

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
      message: current && latest
        ? '当前版本 v' + current + '，最新版本 v' + latest + '。建议前往 GitHub Releases 下载更新。'
        : '建议前往 GitHub Releases 下载新版本。',
      detail: current && latest ? '当前版本 v' + current + ' · 最新版本 v' + latest : '',
      autoEnter: false,
      releases: true,
    };
  }

  let detail = '';
  if (current && latest && current !== latest) {
    detail = '当前版本 v' + current + ' 比清单里的最新版本 v' + latest + ' 还新，可能使用的是开发版。';
  } else if (current) {
    detail = '当前已是最新版本 v' + current + '。';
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
