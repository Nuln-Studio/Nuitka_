(function () {
  const bridge = window.__TAURI__ && window.__TAURI__.core;
  const events = window.__TAURI__ && window.__TAURI__.event;
  const appWindow = window.__TAURI__ && window.__TAURI__.window
    ? window.__TAURI__.window.getCurrentWindow()
    : null;

  const $ = (id) => document.getElementById(id);
  const wizard = $('wizard');
  const main = $('main');
  const verdict = document.querySelector('.verdict');

  const state = {
    python: '',
    pythonPath: '',
    ready: false,
    compiler: '',
    script: '',
    outDir: '',
    name: '',
    icon: '',
    mode: 'onefile',
    console: 'force',
    progress: true,
    download: true,
    smoke: true,
    pythonHint: true,
    degrade: true,
    // 中文路径导致失败时自动换纯英文工作区重试；默认关闭，在设置页打开
    asciiRetry: false,
    extra: '',
    // 高级参数：没有单独的表单控件，但会被预设/导入带进来，并原样交给打包
    plugins: [],
    includePackages: [],
    includeModules: [],
    includeDataDirs: [],
    includeDataFiles: [],
    uacAdmin: false,
    uacUiaccess: false,
    companyName: '',
    productName: '',
    fileVersion: '',
    productVersion: '',
    copyright: '',
    jobs: 0,
    noCompression: false,
    lto: '',
    pythonChoice: '3.12',
    pythonCanPrepare: true,
    // 有版本因本机缺 MSVC 被隐藏时，弹窗里要给「配置 C++ 编译环境」入口
    msvcMissing: false,
    // 设置里填的绝对路径；空表示自动挑
    pythonSetting: '',
    compilerSetting: '',
    autoSave: true,
    presetsEnabled: true,
    settingsPath: '',
    formPath: '',
    presets: [],
    presetsDir: '',
    // 图形模式积木的显示方式，和图形模式的设置共用同一份 settings.json
    blockLabelMode: 'both'
  };
  let pythonChoices = [];

  let mode = 'enter';
  let reportLoaded = false;
  let building = false;
  let settingsFrom = 'config';
  let preflight = false;
  let previewTimer = null;
  let ticker = null;
  let startedAt = 0;

  const prep = {
    active: false,
    startedAt: 0,
    timer: null,
    expanded: false,
    logs: []
  };
  let confirmResolve = null;
  let pythonResolve = null;
  // 从模式选择直接进图形模式时，标准页还没初始化；第一次切回标准再补一次。
  let standardBooted = false;

  /* ---------------- 通用 ---------------- */

  function setBusy(text) {
    $('lead').textContent = text;
    $('ring').classList.remove('hidden');
    $('result').classList.add('hidden');
    $('primary').disabled = true;
    $('prepare').disabled = true;
  }

  function baseName(path) {
    const parts = path.split(/[\\/]/);
    return parts[parts.length - 1] || path;
  }

  // 复制优先走 Clipboard API，失败退回 execCommand：两种方式都不可用时返回 false
  async function copyText(text) {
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

  /* ---------------- 环境准备进度 ---------------- */

  function pad2(value) {
    return String(value).padStart(2, '0');
  }

  function formatClock(date) {
    return pad2(date.getHours()) + ':' + pad2(date.getMinutes()) + ':' + pad2(date.getSeconds());
  }

  function formatElapsed(ms) {
    const total = Math.max(0, Math.floor(ms / 1000));
    const hours = Math.floor(total / 3600);
    const minutes = Math.floor((total % 3600) / 60);
    const seconds = total % 60;
    return hours > 0
      ? hours + ':' + pad2(minutes) + ':' + pad2(seconds)
      : pad2(minutes) + ':' + pad2(seconds);
  }

  function formatBytes(bytes) {
    if (!bytes || bytes < 1) return '0 B';
    const units = ['B', 'KB', 'MB', 'GB'];
    let value = bytes;
    let index = 0;
    while (value >= 1024 && index < units.length - 1) {
      value /= 1024;
      index += 1;
    }
    const digits = index === 0 || value >= 100 ? 0 : 1;
    return value.toFixed(digits) + ' ' + units[index];
  }

  function formatSpeed(bytesPerSecond) {
    if (!isFinite(bytesPerSecond) || bytesPerSecond < 1) return '—';
    return formatBytes(bytesPerSecond) + '/s';
  }

  function formatEta(seconds) {
    if (!isFinite(seconds) || seconds <= 0) return '—';
    if (seconds < 60) return Math.ceil(seconds) + ' 秒';
    if (seconds < 3600) return Math.ceil(seconds / 60) + ' 分';
    return (seconds / 3600).toFixed(1) + ' 小时';
  }

  function formatMinutes(seconds) {
    return Math.max(1, Math.round(seconds / 60)) + ' 分钟';
  }

  function formatMinuteRange(seconds, factor) {
    const low = Math.max(1, Math.round(seconds / 60));
    const high = Math.max(low, Math.round(seconds * factor / 60));
    return low + '–' + high + ' 分钟';
  }

  function sourceLabel(source) {
    if (!source) return '';
    if (source.includes('nju.edu.cn')) return '南大镜像';
    if (source.includes('sourceforge')) return 'SourceForge 镜像';
    if (source.includes('github')) return 'GitHub';
    if (source.includes('tuna.tsinghua')) return '清华 PyPI';
    if (source.includes('pypi')) return 'PyPI';
    return source;
  }

  function qualityFor(speed) {
    if (speed >= 2 * 1024 * 1024) return { label: '流畅', level: 4 };
    if (speed >= 512 * 1024) return { label: '一般', level: 3 };
    if (speed >= 32 * 1024) return { label: '较慢', level: 2 };
    if (speed > 0) return { label: '很慢', level: 1 };
    return { label: '等待', level: 0 };
  }

  function setSignal(level) {
    const signal = $('prepareSignal');
    signal.className = 'signal' + (level > 0 ? ' q' + level : '');
  }

  function setPrepareIndeterminate() {
    $('prepareProgress').classList.add('indeterminate');
    $('prepareFill').style.removeProperty('width');
  }

  function renderPrepareLog() {
    const box = $('prepareLog');
    box.textContent = prep.logs.join('\n');
    box.scrollTop = box.scrollHeight;
  }

  function setPrepareDetails(open) {
    prep.expanded = open;
    $('prepareDetails').classList.toggle('hidden', !open);
    const button = $('togglePrepareDetails');
    button.textContent = open ? '收起详情' : '显示详情';
    button.setAttribute('aria-expanded', open ? 'true' : 'false');
    if (open) renderPrepareLog();
  }

  function addPrepareLog(text) {
    if (!text) return;
    prep.logs.push('[' + formatClock(new Date()) + '] ' + text);
    if (prep.logs.length > 600) prep.logs.shift();
    if (prep.expanded) renderPrepareLog();
  }

  function updatePrepareClock() {
    if (!prep.active) return;
    $('prepareTime').textContent = formatElapsed(Date.now() - prep.startedAt);
  }

  function startPreparePanel() {
    prep.active = true;
    prep.startedAt = Date.now();
    prep.logs = [];
    if (prep.timer) clearInterval(prep.timer);
    prep.timer = setInterval(updatePrepareClock, 1000);

    $('preparePanel').classList.remove('hidden');
    $('result').classList.add('hidden');
    $('prepareStage').textContent = '正在准备环境';
    $('prepareSub').textContent = '正在建立准备流程…';
    $('prepareTime').textContent = '00:00';
    $('prepareSpeed').textContent = '—';
    $('prepareBytes').textContent = '等待下载';
    $('prepareQuality').textContent = '检测中';
    $('prepareEta').textContent = '—';
    $('prepareInfo').textContent = '正在解析下载地址…';
    $('prepareLog').textContent = '';
    setPrepareDetails(false);
    addPrepareLog('开始准备环境');
    setPrepareIndeterminate();
    setSignal(0);
  }

  function stopPrepareTimer() {
    if (prep.timer) {
      clearInterval(prep.timer);
      prep.timer = null;
    }
  }

  function finishPreparePanel() {
    prep.active = false;
    stopPrepareTimer();
    $('preparePanel').classList.add('hidden');
  }

  function failPreparePanel(message) {
    prep.active = false;
    stopPrepareTimer();
    $('prepareStage').textContent = '准备失败';
    $('prepareSub').textContent = '可以重试，或检查网络与安装目录权限';
    $('prepareInfo').textContent = message || '详细信息见程序目录下的 nuitka-rs.log';
    $('prepareProgress').classList.remove('indeterminate');
    $('prepareFill').style.width = '0%';
    $('prepareSpeed').textContent = '—';
    $('prepareBytes').textContent = '已停止';
    $('prepareQuality').textContent = '已停止';
    $('prepareEta').textContent = '—';
    addPrepareLog('准备失败：' + (message || '详细信息见程序目录下的 nuitka-rs.log'));
    setPrepareDetails(true);
    setSignal(0);
  }

  function updatePrepare(payload) {
    if (!prep.active) return;

    let event;
    if (typeof payload === 'string') {
      event = { kind: 'stage', stage: payload };
    } else if (payload && typeof payload === 'object') {
      event = payload;
    } else {
      return;
    }

    const stage = String(event.stage || '');
    const detail = String(event.detail || '');
    const source = sourceLabel(String(event.source || ''));
    const bytes = Math.max(0, Number(event.bytes) || 0);
    const total = Math.max(0, Number(event.total) || 0);
    const speed = Math.max(0, Number(event.speed) || 0);

    if (event.kind === 'log') {
      addPrepareLog(detail || stage);
      return;
    }

    if (stage) {
      $('prepareStage').textContent = stage;
      $('prepareStage').title = stage;
      // 下载进度每 200ms 一条，不往日志里重复刷同一行
      if (event.kind !== 'download') {
        addPrepareLog(detail ? stage + ' · ' + detail : stage);
      }
    }

    const isDownload = event.kind === 'download';
    const sub = isDownload
      ? (source ? '来源：' + source : (detail || '正在下载…'))
      : (detail || '正在处理…');
    $('prepareSub').textContent = sub;
    $('prepareSub').title = detail || source || '';

    const infoText = isDownload ? detail : '';
    $('prepareInfo').textContent = infoText;
    $('prepareInfo').title = detail || '';
    $('prepareInfo').classList.toggle('hidden', !infoText);

    if (isDownload) {
      const known = total > 0 && bytes > 0;
      const percent = known ? Math.max(0, Math.min(100, bytes / total * 100)) : 0;
      if (known) {
        $('prepareProgress').classList.remove('indeterminate');
        $('prepareFill').style.width = percent.toFixed(1) + '%';
      } else {
        setPrepareIndeterminate();
      }
      $('prepareSpeed').textContent = speed > 0 ? formatSpeed(speed) : '等待数据';
      $('prepareBytes').textContent = known
        ? formatBytes(bytes) + ' / ' + formatBytes(total)
        : formatBytes(bytes);
      const quality = qualityFor(speed);
      $('prepareQuality').textContent = quality.label;
      setSignal(quality.level);
      $('prepareEta').textContent = known && speed > 1024
        ? formatEta((total - bytes) / speed)
        : '—';
      return;
    }

    setPrepareIndeterminate();
    $('prepareSpeed').textContent = '—';
    $('prepareBytes').textContent = '本阶段不统计';
    $('prepareQuality').textContent = '—';
    $('prepareEta').textContent = '—';
    setSignal(0);
  }

  function bindPrepareEvents() {
    if (!events) return;
    events.listen('env-progress', function (event) {
      updatePrepare(event.payload);
    });
  }

  function setBuildHead(kind) {
    const title = $('buildTitle');
    const badge = $('buildBadge');
    if (title) {
      title.textContent = kind === 'done' ? '打包完成' : kind === 'failed' ? '打包失败' : '正在打包';
    }
    if (badge) {
      badge.className = 'build-badge ' + kind;
      badge.textContent = kind === 'done' ? 'DONE' : kind === 'failed' ? 'FAILED' : 'RUNNING';
    }
  }

  /* ---------------- 启动向导 ---------------- */

  function showResult(status) {
    finishPreparePanel();
    $('ring').classList.add('hidden');
    $('result').classList.remove('hidden');
    $('primary').disabled = false;
    $('prepare').disabled = false;

    verdict.className = 'verdict';
    if (status.level === '优秀' || status.level === '可用') verdict.classList.add('ok');
    else if (status.level === '待验证' || status.level === '待完善') verdict.classList.add('warn');
    else verdict.classList.add('bad');

    $('levelText').textContent = '环境状态：' + status.level;
    $('pythonText').textContent = status.python;
    $('pythonPath').textContent = status.python_path || '';
    $('nuitkaText').textContent = status.nuitka;
    $('compilerText').textContent = status.compiler;
    $('hint').textContent = status.hint;

    state.python = status.python || '';
    state.pythonPath = status.python_path || '';
    state.ready = !!status.ready;

    if (status.ready) {
      mode = 'enter';
      $('primary').textContent = '进入主界面';
      $('primary').title = '进入主界面';
      $('lead').textContent = '环境检查完成。';
    } else {
      mode = 'prepare';
      $('primary').textContent = '立即准备环境';
      $('primary').title = '选择 Python 版本并准备编译环境';
      $('lead').textContent = '环境尚不完整。';
    }
  }

  function currentPythonChoice() {
    return pythonChoices.find(function (item) {
      return item.version === state.pythonChoice;
    });
  }

  function paintPythonChoice() {
    const choice = currentPythonChoice();
    document.querySelectorAll('.python-option').forEach(function (option) {
      const selected = option.dataset.version === state.pythonChoice;
      option.classList.toggle('selected', selected);
      option.setAttribute('aria-checked', selected ? 'true' : 'false');
    });

    const warning = $('pythonModalWarning');
    if (!choice) {
      $('pythonConfirm').disabled = true;
      warning.textContent = '版本信息不可用，请关闭窗口后重试。';
      warning.classList.remove('hidden');
      warning.classList.add('bad');
      state.pythonCanPrepare = false;
      return;
    }

    state.pythonCanPrepare = choice.can_prepare !== false;
    $('pythonConfirm').disabled = !state.pythonCanPrepare;
    $('msvcInstall').classList.toggle('hidden', !state.msvcMissing);
    warning.textContent = choice.warning || '';
    warning.classList.toggle('hidden', !choice.warning);
    warning.classList.toggle('bad', !state.pythonCanPrepare);
  }

  function renderPythonOptions() {
    const wrap = $('pythonOptions');
    wrap.textContent = '';
    pythonChoices.forEach(function (choice) {
      const button = document.createElement('button');
      button.type = 'button';
      button.className = 'python-option';
      button.dataset.version = choice.version;
      button.setAttribute('role', 'radio');

      const main = document.createElement('span');
      main.className = 'python-option-main';

      const title = document.createElement('span');
      title.className = 'python-option-title';
      title.appendChild(document.createTextNode(choice.label || ('Python ' + choice.version)));
      if (choice.recommended) {
        const tag = document.createElement('span');
        tag.className = 'python-option-tag';
        tag.textContent = '推荐';
        title.appendChild(tag);
      }

      const meta = document.createElement('span');
      meta.className = 'python-option-meta' + (choice.warning ? ' warn' : '');
      const origin = choice.local
        ? (choice.local_ready ? '本机已有' : '本机已有·缺 Nuitka')
        : '需下载';
      meta.textContent = origin + ' · ' + (choice.nuitka || 'Nuitka') + ' · ' + (choice.compiler || '编译器待检测');
      meta.title = choice.warning || choice.local || '';

      main.appendChild(title);
      main.appendChild(meta);

      const check = document.createElement('span');
      check.className = 'python-option-check';
      check.setAttribute('aria-hidden', 'true');

      button.appendChild(main);
      button.appendChild(check);
      button.addEventListener('click', function () {
        state.pythonChoice = choice.version;
        paintPythonChoice();
      });
      wrap.appendChild(button);
    });
    paintPythonChoice();
  }

  async function loadPythonChoices() {
    if (!bridge) return;
    try {
      const data = await bridge.invoke('python_options');
      pythonChoices = data.versions || [];
      state.msvcMissing = !!data.msvc_missing;
      const selected = data.selected || state.pythonChoice;
      if (pythonChoices.some(function (item) { return item.version === selected; })) {
        state.pythonChoice = selected;
      } else if (pythonChoices.length) {
        state.pythonChoice = pythonChoices[0].version;
      }
      renderPythonOptions();
    } catch (error) {
      pythonChoices = [];
      renderPythonOptions();
    }
  }

  function choosePython() {
    return new Promise(function (resolve) {
      if (!pythonChoices.length) {
        $('lead').textContent = 'Python 版本信息加载失败，请稍后重试。';
        resolve(false);
        return;
      }
      pythonResolve = resolve;
      renderPythonOptions();
      $('pythonLayer').classList.remove('hidden');
      const chosen = $('pythonOptions').querySelector('.python-option.selected');
      (chosen || $('pythonConfirm')).focus();
    });
  }

  function finishPython(ok) {
    $('pythonLayer').classList.add('hidden');
    const resolve = pythonResolve;
    pythonResolve = null;
    if (resolve) resolve(ok);
  }

  async function refreshStatus() {
    if (!bridge) {
      $('lead').textContent = '未检测到应用环境，请从桌面程序启动。';
      $('ring').classList.add('hidden');
      return;
    }
    setBusy('正在检查编译环境…');
    try {
      const status = await bridge.invoke('env_status');
      showResult(status);
    } catch (error) {
      $('ring').classList.add('hidden');
      $('lead').textContent = '环境检查失败，请稍后重试。';
      $('primary').disabled = false;
      $('primary').textContent = '重新检查';
      mode = 'retry';
    }
  }

  async function prepareEnv() {
    if (!pythonChoices.length) await loadPythonChoices();
    const picked = await choosePython();
    if (!picked) return;
    await startPrepare(state.pythonChoice || '3.12');
  }

  /* 版本选好之后的部分：目录 → 下载确认 → 真正准备。装完编译器也直接从这段续上 */
  async function startPrepare(python) {
    let base = null;
    try {
      base = await bridge.invoke('pick_dir', { title: '选择环境安装目录' });
    } catch (error) {
      base = null;
    }
    if (!base) return;

    $('prepare').disabled = true;
    $('primary').disabled = true;
    const previousLead = $('lead').textContent;
    $('lead').textContent = '正在检查下载需求…';
    let plan = null;
    try {
      plan = await bridge.invoke('plan_env', { base: base, python: python });
    } catch (error) {
      plan = null;
    }
    if (plan && plan.download_bytes > 0) {
      const confirmed = await confirmDownload(plan);
      if (!confirmed) {
        $('lead').textContent = previousLead;
        $('prepare').disabled = false;
        $('primary').disabled = false;
        return;
      }
    }

    setBusy('正在准备环境，请勿关闭窗口…');
    $('prepare').disabled = true;
    $('primary').textContent = '准备中…';
    startPreparePanel();

    try {
      const status = await bridge.invoke('prepare_env', { base: base, python: python });
      showResult(status);
      $('lead').textContent = '环境准备完成。';
    } catch (error) {
      const reason = typeof error === 'string'
        ? error
        : (error && error.message) || '未知错误';
      failPreparePanel(reason);
      $('ring').classList.add('hidden');
      const shortReason = reason.length > 64 ? reason.slice(0, 64) + '…' : reason;
      $('lead').textContent = '环境准备失败：' + shortReason;
      $('primary').disabled = false;
      $('prepare').disabled = false;
      $('primary').textContent = '重新准备';
      mode = 'prepare';
    }
  }

  /* 装 MSVC 生成工具：无人值守安装，UAC 与许可交给系统安装器，程序只管起进程和重扫 */
  async function configureMsvc() {
    const confirmed = await confirmPrompt(
      '需要配置 C++ 编译环境',
      '将从微软官方安装 C++ 生成工具：约 2–3 GB 下载、5–15 分钟、需要管理员权限。' +
        '安装时系统会弹一次权限确认，请点「是」；许可条款由安装器自己显示。',
      '开始配置',
      '取消'
    );
    if (!confirmed) return;

    finishPython(false);
    $('msvcInstall').disabled = true;
    setBusy('正在配置编译环境，请勿关闭窗口…');
    startPreparePanel();

    try {
      const wanted = state.pythonChoice || '3.13';
      const message = await bridge.invoke('install_msvc', { python: wanted });
      addPrepareLog(message);
      finishPreparePanel();
      $('lead').textContent = message;
      await loadPythonChoices();
      await loadEnv();
      // 装完把用户本来要用的版本选回来，选好就能接着准备，不用再点一次按钮
      if (pythonChoices.some(function (item) { return item.version === wanted; })) {
        state.pythonChoice = wanted;
        paintPythonChoice();
      }
      const picked = await choosePython();
      if (picked) await startPrepare(state.pythonChoice || wanted);
    } catch (error) {
      const reason = typeof error === 'string'
        ? error
        : (error && error.message) || '未知错误';
      failPreparePanel(reason);
      $('lead').textContent = '配置编译环境失败：'
        + (reason.length > 64 ? reason.slice(0, 64) + '…' : reason);
    } finally {
      $('msvcInstall').disabled = false;
    }
  }

  /* ---------------- 主界面：环境条 ---------------- */

  function levelClass(level) {
    if (level === '优秀' || level === '可用') return 'ok';
    if (level === '待验证' || level === '待完善') return 'warn';
    return 'bad';
  }

  async function loadEnv() {
    $('envDot').className = 'env-dot';
    $('envText').textContent = '正在检测环境…';
    try {
      const status = await bridge.invoke('env_status');
      state.python = status.python || '';
      state.pythonPath = status.python_path || '';
      state.ready = !!status.ready;
      state.compiler = status.compiler_kind || '';
      $('envDot').className = 'env-dot ' + levelClass(status.level);
      let text = [status.python, status.nuitka, status.compiler].join(' · ');
      if (status.ready && !status.verified) text += ' · 未跑编译自检';
      $('envText').textContent = text;
    } catch (error) {
      $('envDot').className = 'env-dot bad';
      $('envText').textContent = '环境检测失败，详细信息见 nuitka-rs.log';
      state.ready = false;
    }
    update();
    paintSettings();
  }

  async function loadReport() {
    const box = $('envReport');
    if (!box.classList.contains('hidden')) {
      box.classList.add('hidden');
      return;
    }
    box.classList.remove('hidden');
    if (reportLoaded) return;
    try {
      const data = await bridge.invoke('scan');
      box.textContent = [
        'Python  ' + (data.python || '—'),
        'Nuitka  ' + (data.nuitka || '—'),
        '编译器  ' + (data.compilers || '—'),
        '编译自检 ' + (data.selfcheck || '—'),
        '推荐    ' + (data.recommendation || '—')
      ].join('\n\n');
      reportLoaded = true;
    } catch (error) {
      box.textContent = '扫描失败，详细信息见 nuitka-rs.log';
    }
  }

  /* ---------------- 页面切换 ---------------- */

  function showPage(name) {
    $('pageConfig').classList.toggle('hidden', name !== 'config');
    $('pageBuild').classList.toggle('hidden', name !== 'build');
    $('pageSettings').classList.toggle('hidden', name !== 'settings');
    $('pageAbout').classList.toggle('hidden', name !== 'about');
    $('pageFeedback').classList.toggle('hidden', name !== 'feedback');
  }

  let gaugeTarget = 0;
  let gaugeShown = 0;
  let gaugeRaf = null;
  let gaugeCreep = null;
  let gaugeRunning = false;

  function renderGauge(value) {
    const clamped = Math.max(0, Math.min(100, value));
    $('gaugeBar').style.width = clamped + '%';
    $('gaugePercent').textContent = String(Math.round(clamped));
  }

  // 逐帧追目标值：目标是单调的，画面就是平滑的
  function tickGauge() {
    const diff = gaugeTarget - gaugeShown;
    if (Math.abs(diff) < 0.1) {
      gaugeShown = gaugeTarget;
    } else {
      gaugeShown += diff * 0.09 + (diff > 0 ? 0.05 : -0.05);
    }
    renderGauge(gaugeShown);
    if (gaugeRunning || Math.abs(gaugeTarget - gaugeShown) > 0.05) {
      gaugeRaf = requestAnimationFrame(tickGauge);
    } else {
      gaugeRaf = null;
    }
  }

  function startGaugeLoop() {
    if (!gaugeRaf) gaugeRaf = requestAnimationFrame(tickGauge);
  }

  function raiseGauge(percent) {
    if (typeof percent !== 'number' || !isFinite(percent)) return;
    // 只升不降：Nuitka 会把模块计数重来一遍，倒退的数值直接丢掉
    gaugeTarget = Math.max(gaugeTarget, percent);
    startGaugeLoop();
  }

  function resetGauge() {
    gaugeRunning = false;
    gaugeTarget = 0;
    gaugeShown = 0;
    renderGauge(0);
  }

  // 卡在某个阶段时慢慢往前挪，别让进度条像死了一样停住
  function beginGaugeCreep() {
    stopGaugeCreep();
    gaugeCreep = setInterval(function () {
      if (!gaugeRunning || gaugeTarget >= 96) return;
      gaugeTarget = Math.min(96, gaugeTarget + 0.4);
      startGaugeLoop();
    }, 700);
  }

  function stopGaugeCreep() {
    if (gaugeCreep) {
      clearInterval(gaugeCreep);
      gaugeCreep = null;
    }
  }

  function setGaugeState(kind) {
    const gauge = document.querySelector('.gauge');
    gauge.className = 'gauge' + (kind ? ' ' + kind : '');
  }

  function setStage(text) {
    if (typeof text === 'string' && text) $('buildStage').textContent = text;
  }

  function setMeta(text) {
    $('buildMeta').textContent = text || '';
  }

  /* ---------------- 弹窗 ---------------- */

  function showModal(title, body, kind) {
    const modal = document.querySelector('.modal');
    modal.classList.toggle('warn', kind === 'warn');
    $('modalTitle').textContent = title;
    $('modalBody').textContent = body;

    const showLog = kind !== 'warn';
    $('modalLog').classList.toggle('hidden', !showLog);
    document.querySelector('.modal-note').classList.toggle('hidden', !showLog);

    $('modalLayer').classList.remove('hidden');
  }

  function hideModal() {
    $('modalLayer').classList.add('hidden');
  }

  function finishConfirm(ok) {
    $('confirmLayer').classList.add('hidden');
    const resolve = confirmResolve;
    confirmResolve = null;
    if (resolve) resolve(ok);
  }

  function confirmDownload(plan) {
    return new Promise(function (resolve) {
      confirmResolve = resolve;
      $('confirmTitle').textContent = plan.title || '需要下载编译环境';
      const body = $('confirmBody');
      body.textContent = '';

      const lead = document.createElement('p');
      lead.className = 'confirm-lead';
      lead.textContent = '目标 Python ' + (plan.python || state.pythonChoice)
        + '：包含 Nuitka、编译器和首次编译自检。';
      body.appendChild(lead);

      const hero = document.createElement('div');
      hero.className = 'confirm-hero';
      const local = document.createElement('div');
      local.className = 'confirm-hero-item';
      local.innerHTML = '<span>本机预计</span><strong>'
        + formatMinuteRange(plan.full_seconds, 1.2)
        + '</strong><small>从零建立，网络好</small>';
      const measured = document.createElement('div');
      measured.className = 'confirm-hero-item';
      measured.innerHTML = '<span>开发者实测</span><strong>'
        + formatMinutes(plan.measured_seconds)
        + '</strong><small>网络好的成绩</small>';
      hero.appendChild(local);
      hero.appendChild(measured);
      body.appendChild(hero);

      const list = document.createElement('ul');
      list.className = 'confirm-list';
      (plan.items || []).forEach(function (item) {
        const row = document.createElement('li');
        const text = document.createElement('span');
        text.textContent = item;
        row.appendChild(text);
        list.appendChild(row);
      });
      body.appendChild(list);

      const total = document.createElement('p');
      total.className = 'confirm-total';
      total.textContent = '本次下载 ' + formatBytes(plan.download_bytes)
        + ' · 磁盘占用约 ' + formatBytes(plan.disk_bytes);
      body.appendChild(total);

      const eta = document.createElement('p');
      eta.className = 'confirm-eta';
      eta.textContent = '本次预计约 '
        + formatMinutes(plan.eta_seconds)
        + '（按当前缺少的组件和本机 CPU 估算）。';
      body.appendChild(eta);

      $('confirmOk').textContent = '开始下载';
      $('confirmCancel').textContent = '取消';
      $('confirmNote').classList.remove('hidden');
      $('confirmOk').onclick = function () { finishConfirm(true); };
      $('confirmCancel').onclick = function () { finishConfirm(false); };
      $('confirmLayer').classList.remove('hidden');
      $('confirmOk').focus();
    });
  }

  /* 复用一个确认框，只换标题/正文/按钮文案 */
  function confirmPrompt(title, bodyText, okLabel, cancelLabel) {
    return new Promise(function (resolve) {
      confirmResolve = resolve;
      $('confirmTitle').textContent = title;
      const body = $('confirmBody');
      body.textContent = '';
      const lead = document.createElement('p');
      lead.className = 'confirm-lead';
      lead.textContent = bodyText;
      body.appendChild(lead);

      $('confirmOk').textContent = okLabel;
      $('confirmCancel').textContent = cancelLabel;
      // 这条说明只属于下载流程，别的确认框不能带出来
      $('confirmNote').classList.add('hidden');
      $('confirmOk').disabled = false;
      $('confirmOk').onclick = function () { finishConfirm(true); };
      $('confirmCancel').onclick = function () { finishConfirm(false); };
      $('confirmLayer').classList.remove('hidden');
      $('confirmOk').focus();
    });
  }

  /* ---------------- 主界面：表单 ---------------- */

  function request() {
    return {
      python: state.pythonPath,
      script: state.script,
      out_dir: state.outDir,
      name: state.name,
      icon: state.icon,
      onefile: state.mode === 'onefile',
      console: state.console === 'force',
      show_progress: state.progress,
      download: state.download,
      smoke: state.smoke,
      degrade: state.degrade,
      ascii_retry: state.asciiRetry,
      compiler: state.compiler,
      extra: state.extra,
      plugins: state.plugins,
      include_packages: state.includePackages,
      include_modules: state.includeModules,
      include_data_dirs: state.includeDataDirs,
      include_data_files: state.includeDataFiles,
      uac_admin: state.uacAdmin,
      uac_uiaccess: state.uacUiaccess,
      company_name: state.companyName,
      product_name: state.productName,
      file_version: state.fileVersion,
      product_version: state.productVersion,
      copyright: state.copyright,
      jobs: state.jobs,
      no_compression: state.noCompression,
      lto: state.lto
    };
  }

  function canBuild() {
    return !!(state.script && state.pythonPath && state.ready);
  }

  function targetPath() {
    if (!state.script || !state.outDir) return '';
    const stem = (state.script.split(/[\\/]/).pop() || '').replace(/\.py$/i, '');
    const name = state.name || stem;
    const leaf = state.mode === 'onefile' ? name + '.exe' : name + '.dist\\';
    return state.outDir.replace(/[\\/]+$/, '') + '\\' + leaf;
  }

  // 图标预览：按路径缓存，同一个 .ico 只读一次
  let previewPath = '';

  async function refreshIconPreview() {
    const img = $('iconPreview');
    if (!img) return;
    const path = state.icon || '';
    if (!path) {
      img.hidden = true;
      img.removeAttribute('src');
      previewPath = '';
      return;
    }
    if (path === previewPath) {
      img.hidden = false;
      return;
    }
    try {
      const data = await bridge.invoke('icon_preview', { path });
      if (state.icon !== path) return;          // 期间用户换了图标，丢弃这次结果
      img.src = 'data:image/x-icon;base64,' + data;
      img.hidden = false;
      previewPath = path;
    } catch (error) {
      img.hidden = true;
      img.removeAttribute('src');
      previewPath = '';
      $('iconPath').title = String(error);
    }
  }

  function update() {
    $('scriptName').textContent = state.script ? baseName(state.script) : '未选择';
    $('scriptPath').textContent = state.script || '';
    $('scriptPath').title = state.script || '';
    $('outPath').textContent = state.outDir || '未选择';
    $('outPath').title = state.outDir || '';
    $('iconPath').textContent = state.icon ? baseName(state.icon) : '未选择';
    $('iconPath').title = state.icon || '';
    refreshIconPreview();

    if (!building) {
      const status = $('statusText');
      if (!state.script) status.textContent = '尚未选择入口脚本';
      else if (!state.ready) status.textContent = '环境不完整，请返回向导准备环境';
      else if (!state.outDir) status.textContent = '还没有选择输出目录';
      else status.textContent = '就绪，可以开始打包';
    }

    $('startBuild').disabled = building || !canBuild();
    $('resetForm').disabled = building;
    $('copyCmd').disabled = building;

    const hint = $('targetHint');
    hint.textContent = targetPath();
  }

  function bindSegmented(id, key) {
    const group = $(id);
    group.addEventListener('click', function (event) {
      const button = event.target.closest('button');
      if (!button || building) return;
      state[key] = button.dataset.value;
      Array.prototype.forEach.call(group.children, function (child) {
        child.classList.toggle('on', child === button);
      });
      update();
    });
  }

  /* ---------------- 配置记忆 ---------------- */

  function formOf() {
    return {
      script: state.script,
      out_dir: state.outDir,
      name: state.name,
      icon: state.icon,
      mode: state.mode,
      console: state.console,
      progress: state.progress,
      download: state.download,
      smoke: state.smoke,
      python_hint: state.pythonHint,
      degrade: state.degrade,
      ascii_retry: state.asciiRetry,
      extra: state.extra,
      plugins: state.plugins,
      include_packages: state.includePackages,
      include_modules: state.includeModules,
      include_data_dirs: state.includeDataDirs,
      include_data_files: state.includeDataFiles,
      uac_admin: state.uacAdmin,
      uac_uiaccess: state.uacUiaccess,
      company_name: state.companyName,
      product_name: state.productName,
      file_version: state.fileVersion,
      product_version: state.productVersion,
      copyright: state.copyright,
      jobs: state.jobs,
      no_compression: state.noCompression,
      lto: state.lto
    };
  }

  function paintSegment(id, value) {
    Array.prototype.forEach.call($(id).children, function (child) {
      child.classList.toggle('on', child.dataset.value === value);
    });
  }

  // 缺的字段走默认值，别让旧配置把界面搞成半空
  function applyForm(form) {
    if (!form) return;
    state.script = form.script || '';
    state.outDir = form.out_dir || '';
    state.name = form.name || '';
    state.icon = form.icon || '';
    state.mode = form.mode === 'standalone' ? 'standalone' : 'onefile';
    state.console = form.console === 'disable' ? 'disable' : 'force';
    state.progress = form.progress !== false;
    state.download = form.download !== false;
    state.smoke = form.smoke !== false;
    state.pythonHint = form.python_hint !== false;
    state.degrade = form.degrade !== false;
    state.asciiRetry = form.ascii_retry === true;
    state.extra = form.extra || '';
    state.plugins = Array.isArray(form.plugins) ? form.plugins : [];
    state.includePackages = Array.isArray(form.include_packages) ? form.include_packages : [];
    state.includeModules = Array.isArray(form.include_modules) ? form.include_modules : [];
    state.includeDataDirs = Array.isArray(form.include_data_dirs) ? form.include_data_dirs : [];
    state.includeDataFiles = Array.isArray(form.include_data_files) ? form.include_data_files : [];
    state.uacAdmin = form.uac_admin === true;
    state.uacUiaccess = form.uac_uiaccess === true;
    state.companyName = form.company_name || '';
    state.productName = form.product_name || '';
    state.fileVersion = form.file_version || '';
    state.productVersion = form.product_version || '';
    state.copyright = form.copyright || '';
    const jobs = Number(form.jobs);
    state.jobs = Number.isFinite(jobs) && jobs > 0 ? Math.min(128, Math.floor(jobs)) : 0;
    state.noCompression = form.no_compression === true;
    state.lto = form.lto === 'yes' || form.lto === 'no' ? form.lto : '';

    $('appName').value = state.name;
    $('extraArgs').value = state.extra;
    $('dataDirs').value = state.includeDataDirs.join('\n');
    $('dataFiles').value = state.includeDataFiles.join('\n');
    $('optProgress').checked = state.progress;
    $('optDownload').checked = state.download;
    $('optSmoke').checked = state.smoke;
    $('optPythonHint').checked = state.pythonHint;
    $('optDegrade').checked = state.degrade;
    $('optAscii').checked = state.asciiRetry;
    paintSegment('modeSeg', state.mode);
    paintSegment('consoleSeg', state.console);
    update();
  }

  /* ---------------- 预设 ---------------- */

  function selectedPreset() {
    const select = $('presetSelect');
    return state.presets.find(function (preset) {
      return preset.name === select.value;
    }) || null;
  }

  function paintPresetHint() {
    const preset = selectedPreset();
    if (!preset) {
      $('presetHint').textContent = '';
      return;
    }
    const parts = [];
    if (preset.description) parts.push(preset.description);
    if (!preset.valid) parts.push('读不了：' + preset.error);
    if (state.presetsDir) parts.push('文件 ' + preset.file + '，可直接编辑');
    $('presetHint').textContent = parts.join(' · ');
  }

  function paintPresetVisibility() {
    const group = $('presetGroup');
    if (group) group.classList.toggle('hidden', !state.presetsEnabled);
    if ($('settingsPresetsDir')) {
      $('settingsPresetsDir').textContent = state.presetsDir
        ? '预设目录  ' + state.presetsDir
        : '';
    }
  }

  function paintPresets() {
    const select = $('presetSelect');
    const previous = select.value;
    select.textContent = '';
    if (!state.presets.length) {
      const option = document.createElement('option');
      option.value = '';
      option.textContent = '还没有预设';
      select.appendChild(option);
      $('presetApply').disabled = true;
      $('presetReset').disabled = true;
      $('presetHint').textContent = '预设会在程序目录下自动生成。';
      paintPresetVisibility();
      return;
    }
    state.presets.forEach(function (preset) {
      const option = document.createElement('option');
      option.value = preset.name;
      const label = preset.title || preset.name;
      option.textContent = preset.valid ? label : label + '（无效）';
      select.appendChild(option);
    });
    const keep = state.presets.some(function (preset) { return preset.name === previous; });
    select.value = keep ? previous : state.presets[0].name;
    $('presetApply').disabled = false;
    $('presetReset').disabled = false;
    paintPresetHint();
    paintPresetVisibility();
  }

  async function loadPresets() {
    if (!bridge) return;
    try {
      state.presetsDir = await bridge.invoke('presets_dir');
      const list = await bridge.invoke('presets_list');
      state.presets = Array.isArray(list) ? list : [];
    } catch (error) {
      state.presets = [];
    }
    paintPresets();
    paintPresetCommandFromSelection();
  }

  // 预设是「参数模板」：里面留空的项不覆盖当前项目（脚本、输出目录、名字、图标）。
  // 套用前强制补全文件属性：公司/产品/版本必填，版权可空。
  let pendingPreset = null;

  function presetMetaValues() {
    return {
      company: $('presetCompany').value.trim(),
      product: $('presetProduct').value.trim(),
      fileVersion: $('presetFileVersion').value.trim(),
      productVersion: $('presetProductVersion').value.trim(),
      copyright: $('presetCopyright').value.trim()
    };
  }

  function versionOk(value) {
    return /^\d+(\.\d+){0,3}$/.test(value);
  }

  function validatePresetMeta(showError) {
    const values = presetMetaValues();
    let error = '';
    if (!values.company) error = '请填写公司名';
    else if (!values.product) error = '请填写产品名';
    else if (!values.fileVersion) error = '请填写文件版本，例如 1.0.0.0';
    else if (!versionOk(values.fileVersion)) error = '文件版本只能是数字和点，例如 1.0.0.0';
    else if (!values.productVersion) error = '请填写产品版本，例如 1.0.0.0';
    else if (!versionOk(values.productVersion)) error = '产品版本只能是数字和点，例如 1.0.0.0';
    if (showError) $('presetMetaError').textContent = error;
    $('presetMetaOk').disabled = !!error;
    return !error;
  }

  function openPresetMeta(preset, imported) {
    pendingPreset = { preset: preset, imported: imported };
    const form = imported.form || {};
    const native = baseName(state.script).replace(/\.py$/i, '');
    $('presetCompany').value = form.company_name || state.companyName || '';
    $('presetProduct').value = form.product_name || state.productName || state.name || native || '';
    $('presetFileVersion').value = form.file_version || state.fileVersion || '1.0.0.0';
    $('presetProductVersion').value = form.product_version || state.productVersion || '1.0.0.0';
    $('presetCopyright').value = form.copyright || state.copyright || '';
    $('presetMetaError').textContent = '';
    validatePresetMeta(false);
    $('presetMetaLayer').classList.remove('hidden');
    $('presetCompany').focus();
  }

  function closePresetMeta() {
    $('presetMetaLayer').classList.add('hidden');
    pendingPreset = null;
  }

  async function confirmPresetMeta() {
    if (!pendingPreset || !validatePresetMeta(true)) return;
    const preset = pendingPreset.preset;
    const imported = pendingPreset.imported;
    const form = imported.form;
    const meta = presetMetaValues();
    const keep = {
      script: state.script,
      outDir: state.outDir,
      name: state.name,
      icon: state.icon
    };
    try {
      applyForm(form);
      if (!form.script) state.script = keep.script;
      if (!form.out_dir) state.outDir = keep.outDir;
      if (!form.name) state.name = keep.name;
      if (!form.icon) state.icon = keep.icon;
      // 弹窗里填的覆盖预设里的值
      state.companyName = meta.company;
      state.productName = meta.product;
      state.fileVersion = meta.fileVersion;
      state.productVersion = meta.productVersion;
      state.copyright = meta.copyright;
      if (imported.python) state.pythonSetting = imported.python;
      if (imported.compiler) state.compilerSetting = imported.compiler;
      $('appName').value = state.name;
      update();
      saveSwitches();
      await persistSettings();
      await loadEnv();
      paintSettings();
      closePresetMeta();
      $('presetHint').textContent = '已套用「' + (preset.title || preset.name) + '」';
      await paintPresetCommand();
      const missing = imported.missing || [];
      if (missing.length) {
        showModal(
          '预设部分失效',
          '这些路径在这台机器上找不到：' + missing.join('、') + '。其余参数已应用。',
          'warn'
        );
      }
    } catch (error) {
      showModal('套用预设失败', String(error && error.message ? error.message : error), 'warn');
    }
  }

  async function applyPreset() {
    const preset = selectedPreset();
    if (!preset || !bridge) return;
    if (!preset.valid) {
      showModal('这个预设读不了', preset.error, 'warn');
      return;
    }
    try {
      const imported = await bridge.invoke('preset_load', { name: preset.name });
      openPresetMeta(preset, imported);
    } catch (error) {
      showModal('读取预设失败', String(error && error.message ? error.message : error), 'warn');
    }
  }

  // 预设命令预览：把表单值并到当前请求上，不改变真实状态
  function requestWithForm(form) {
    const request = request();
    if (!form) return request;
    request.onefile = form.mode !== 'standalone';
    request.console = form.console === 'force';
    request.show_progress = form.progress !== false;
    request.download = form.download !== false;
    request.smoke = form.smoke !== false;
    request.degrade = form.degrade !== false;
    request.ascii_retry = form.ascii_retry === true;
    request.extra = form.extra || '';
    request.plugins = form.plugins || [];
    request.include_packages = form.include_packages || [];
    request.include_modules = form.include_modules || [];
    request.include_data_dirs = form.include_data_dirs || [];
    request.include_data_files = form.include_data_files || [];
    request.uac_admin = form.uac_admin === true;
    request.uac_uiaccess = form.uac_uiaccess === true;
    request.company_name = form.company_name || '';
    request.product_name = form.product_name || '';
    request.file_version = form.file_version || '';
    request.product_version = form.product_version || '';
    request.copyright = form.copyright || '';
    request.jobs = Number(form.jobs) > 0 ? Number(form.jobs) : 0;
    request.no_compression = form.no_compression === true;
    request.lto = form.lto === 'yes' || form.lto === 'no' ? form.lto : '';
    if (form.script) request.script = form.script;
    if (form.out_dir) request.out_dir = form.out_dir;
    if (form.name) request.name = form.name;
    if (form.icon) request.icon = form.icon;
    return request;
  }

  async function showPresetCommand(value) {
    if (!bridge) return;
    if (!value || !value.script) {
      $('presetCommand').value = '';
      return;
    }
    try {
      $('presetCommand').value = await bridge.invoke('preview_command', { request: value });
    } catch (error) {
      $('presetCommand').value = '';
    }
  }

  async function paintPresetCommand() {
    await showPresetCommand(request());
  }

  async function paintPresetCommandFromSelection() {
    const preset = selectedPreset();
    if (!preset || !preset.valid || !bridge) {
      $('presetCommand').value = '';
      return;
    }
    try {
      const imported = await bridge.invoke('preset_load', { name: preset.name });
      await showPresetCommand(requestWithForm(imported.form));
    } catch (error) {
      $('presetCommand').value = '';
    }
  }

  async function resetPreset() {
    const preset = selectedPreset();
    if (!preset || !bridge) return;
    const ok = await confirmPrompt(
      '重置预设',
      '把「' + (preset.title || preset.name) + '」恢复成内置版本？你对这个文件的修改会丢失。',
      '重置',
      '取消'
    );
    if (!ok) return;
    try {
      await bridge.invoke('presets_reset', { name: preset.name });
      await loadPresets();
      $('presetHint').textContent = '已重置「' + (preset.title || preset.name) + '」';
    } catch (error) {
      showModal('重置失败', String(error && error.message ? error.message : error), 'warn');
    }
  }

  async function openPresetDir() {
    if (!bridge) return;
    try {
      const dir = state.presetsDir || await bridge.invoke('presets_dir');
      await bridge.invoke('open_path', { path: dir });
    } catch (error) {
      showModal('打不开预设目录', String(error && error.message ? error.message : error), 'warn');
    }
  }

  async function importPreset() {
    if (!bridge) return;
    try {
      const file = await bridge.invoke('import_preset');
      if (!file) return;
      await loadPresets();
      const imported = state.presets.find(function (preset) {
        return preset.file === file;
      });
      if (imported) $('presetSelect').value = imported.name;
      paintPresetHint();
      $('settingsStatus').textContent = '已导入预设：' + file;
    } catch (error) {
      showModal('导入预设失败', String(error && error.message ? error.message : error), 'warn');
    }
  }

  async function loadConfig() {
    if (!bridge) return;
    try {
      const config = await bridge.invoke('read_config');
      const settings = config.settings || {};
      state.autoSave = settings.auto_save_last !== false;
      state.presetsEnabled = settings.presets !== false;
      state.pythonSetting = settings.python || '';
      state.compilerSetting = settings.compiler || '';
      state.settingsPath = config.settings_path || '';
      state.formPath = config.form_path || '';
      state.blockLabelMode = ['native', 'chinese', 'both'].includes(settings.block_label_mode)
        ? settings.block_label_mode
        : 'both';
      // 关掉自动保存就不碰表单，用户是想从空白开始
      if (state.autoSave && config.form) applyForm(config.form);
      paintSettings();
    } catch (error) {
      // 配置读不出来不影响打包，用默认值继续
    }
  }

  async function persistSettings() {
    if (!bridge) return;
    try {
      await bridge.invoke('write_settings', {
        payload: {
          auto_save_last: state.autoSave,
          presets: state.presetsEnabled,
          python: state.pythonSetting || '',
          compiler: state.compilerSetting || '',
          block_label_mode: state.blockLabelMode || 'both'
        }
      });
    } catch (error) {
      $('settingsStatus').textContent =
        '设置没保存上：' + (error && error.message ? error.message : error);
    }
  }

  function compilerLabel(kind) {
    if (!kind) return '没有找到可用编译器';
    if (kind === 'gcc') return 'winlibs gcc';
    return 'MSVC ' + kind.replace('msvc:', '');
  }

  function paintSettings() {
    // 正在输入的框别被刷新覆盖，光标跳走很难受
    if (document.activeElement !== $('pythonInput')) {
      $('pythonInput').value = state.pythonSetting || '';
    }
    if (document.activeElement !== $('compilerInput')) {
      $('compilerInput').value = state.compilerSetting || '';
    }
    $('settingsPython').textContent = state.python
      ? '当前生效  ' + state.python + (state.pythonPath ? '  ' + state.pythonPath : '')
      : '当前没有找到可用的 Python';
    $('settingsCompiler').textContent = state.compiler
      ? '当前生效  ' + compilerLabel(state.compiler)
      : (state.compilerSetting ? '这个路径下没有可用工具链' : '当前没有找到可用的编译器');
    $('optAutoSave').checked = state.autoSave;
    $('optPresets').checked = state.presetsEnabled;
    if ($('blockLabelMode')) $('blockLabelMode').value = state.blockLabelMode || 'both';
    paintPresetVisibility();
    // 行为开关现在住在设置页：每次进来都按 state 重画一遍，免得显示和实际用的不一致
    $('optProgress').checked = state.progress;
    $('optDownload').checked = state.download;
    $('optSmoke').checked = state.smoke;
    $('optPythonHint').checked = state.pythonHint;
    $('optDegrade').checked = state.degrade;
    $('optAscii').checked = state.asciiRetry;
    $('settingsFiles').textContent = state.settingsPath ? '软件设置  ' + state.settingsPath : '';
    $('settingsFormPath').textContent = state.formPath ? '上次配置  ' + state.formPath : '';
  }

  /* ---------------- 打包 ---------------- */

  function startTicker() {
    stopTicker();
    startedAt = Date.now();
    ticker = setInterval(function () {
      setMeta('已用时 ' + Math.round((Date.now() - startedAt) / 1000) + ' 秒');
    }, 1000);
    setMeta('已用时 0 秒');
  }

  function stopTicker() {
    if (ticker) {
      clearInterval(ticker);
      ticker = null;
    }
  }

  function finishBuild() {
    building = false;
    gaugeRunning = false;
    stopGaugeCreep();
    stopTicker();
    $('cancelBuild').classList.add('hidden');
    $('startBuild').disabled = !canBuild();
    $('resetForm').disabled = false;
    $('copyCmd').disabled = false;
  }

  /* 单文件的体积全靠 Python 里的 zstandard；缺了就先问一句再补装 */
  async function ensureCompression() {
    preflight = true;
    try {
      let ready = true;
      try {
        ready = await bridge.invoke('compression_ready', { python: state.pythonPath });
      } catch (error) {
        // 探不出来就别拦着打包，让 Nuitka 自己决定
        ready = true;
      }
      if (ready) return true;

      const install = await confirmPrompt(
        '单文件压缩组件缺失',
        '当前 Python 环境里没有 zstandard，Nuitka 会把整个 payload 不压缩直接塞进 exe，'
          + '体积会大一倍以上。装一下大约 0.5 MB，之后所有单文件打包都能压。',
        '装好再打包',
        '不压缩直接打包'
      );
      if (!install) return true;

      try {
        await bridge.invoke('install_compression', { python: state.pythonPath });
      } catch (error) {
        showModal('压缩组件没装上', String(error) + '。再点一次打包可以选「不压缩直接打包」。', 'warn');
        return false;
      }
      return true;
    } finally {
      preflight = false;
    }
  }

  /*
   * 打包前先确认一下用的哪个 Python。
   *
   * 静态查依赖那套已经砍了：按模块名猜 pip 包，猜不对就会让人去装一个不存在的包，
   * 代价比收益大。缺库这件事交给「打包后跑一次产物」去抓，抓到了再把矛头指回环境。
   * 这里只做一件事：不管你用的是哪个 Python 都提醒一次，并把当前路径摆出来。
   */
  async function confirmPython() {
    if (!state.pythonHint) return true;        // 用户关掉了这条提醒，就别每次打包都拦一下
    if (!state.pythonPath || !bridge) return true;

    const go = await confirmPrompt(
      '关于 Python 环境',
      '请确认你的脚本在本地能够正常运行——Nuitka++ 只对打包流程负责，\n'
        + '不对脚本及项目本身的可运行性、完整性负责。\n\n'
        + '强烈建议使用非 Nuitka++ 自行下载的 Python。\n'
        + '自带的那份只装了编译要用的东西，脚本自己的第三方库一个也没有，\n'
        + '用它打出来的 exe 很可能一启动就报缺库。\n'
        + '如果你本来就用这份 Python 做开发，且脚本在本地能正常跑通，\n'
        + '那基本可以忽略这条提醒。\n\n'
        + '当前选择的 Python：\n' + state.pythonPath + '\n\n'
        + '产物提示库缺失时，未必是 Nuitka++ 出了问题——先回头看看这个 Python 环境够不够跑通你的脚本。',
      '忽略，继续打包',
      '跳到配置页'
    );

    if (!go) {
      openSettingsPage();
      return false;
    }
    return true;
  }
  async function startBuild() {
    if (building || preflight) return;
    if (!state.script) {
      showModal('还差一步', '先选一个要打包的 Python 脚本。', 'warn');
      return;
    }
    if (!state.ready) {
      showModal('环境还没准备好', '请回到启动向导，点「准备环境」把 Python 和编译器装好。', 'warn');
      return;
    }
    if (!state.outDir) {
      showModal('还没选输出目录', '打包生成的 exe 需要一个地方存放。', 'warn');
      return;
    }
    if (state.mode === 'onefile' && !(await ensureCompression())) return;
    if (!(await confirmPython())) return;

    // 打包前先记住这份配置：失败也能从上次的参数直接重试
    if (state.autoSave && bridge) {
      bridge.invoke('write_form', { form: formOf() }).catch(function () {
        // 存不上不影响打包
      });
    }

    building = true;
    setBuildHead('running');
    $('buildScript').textContent = baseName(state.script);
    $('buildScript').title = state.script;
    $('buildOut').textContent = state.outDir;
    $('buildOut').title = state.outDir;
    $('buildMode').textContent = state.mode === 'onefile' ? '单文件' : '单目录';
    $('buildTargetPath').textContent = targetPath();
    $('buildTargetPath').title = targetPath();
    showPage('build');
    setGaugeState('running');
    resetGauge();
    gaugeRunning = true;
    beginGaugeCreep();
    setStage('正在收集环境信息…');
    startTicker();
    $('cancelBuild').classList.remove('hidden');
    $('openOut').classList.add('hidden');
    $('buildAgain').classList.add('hidden');
    $('startBuild').disabled = true;

    try {
      const result = await bridge.invoke('start_build', { request: request() });
      if (result.ok) {
        gaugeRunning = false;
        gaugeTarget = 100;
        gaugeShown = 100;
        renderGauge(100);
        setGaugeState('done');
        setBuildHead('done');
        setStage('打包完成');
        setMeta('用时 ' + result.seconds + ' 秒');
        $('openOut').classList.remove('hidden');
        $('buildAgain').classList.remove('hidden');
        const notices = result.notices || [];
        if (result.escaped_to) {
          showModal(
            '已换到纯英文目录重新打包',
            notices.length
              ? notices.join('\n')
              : '路径里有中文，这次在 ' + result.escaped_to
                + ' 里编译，产物已经放回原来的输出目录。',
            'warn'
          );
        } else if (notices.length) {
          showModal('打包完成，但没有压缩', notices.join('\n'), 'warn');
        }
      } else {
        gaugeRunning = false;
        setGaugeState('failed');
        setBuildHead('failed');
        setStage('打包失败');
        setMeta('');
        // 失败也要把提示带上：内存不足降级、缺 zstandard 这类说明不能只留在日志里
        const notices = result.notices || [];
        const detail = notices.length ? result.detail + '\n\n' + notices.join('\n') : result.detail;
        showModal('打包失败', detail);
      }
    } catch (error) {
      gaugeRunning = false;
      setGaugeState('failed');
      setBuildHead('failed');
      setStage('打包失败');
      setMeta('');
      showModal('打包失败', String(error));
    } finally {
      finishBuild();
    }
  }

  /* ---------------- 主界面：交互 ---------------- */

  $('pickScript').addEventListener('click', async function () {
    if (building) return;
    const picked = await bridge.invoke('pick_script', { title: '选择要打包的 Python 脚本' });
    if (!picked) return;
    state.script = picked;
    update();
    paintPresetCommandFromSelection();
  });

  $('pickOut').addEventListener('click', async function () {
    if (building) return;
    const picked = await bridge.invoke('pick_dir', { title: '选择输出目录' });
    if (!picked) return;
    state.outDir = picked;
    update();
    paintPresetCommandFromSelection();
  });

  $('pickIcon').addEventListener('click', async function () {
    if (building) return;
    const picked = await bridge.invoke('pick_icon', { title: '选择程序图标' });
    if (!picked) return;
    state.icon = picked;
    update();
  });

  $('appName').addEventListener('input', function (event) {
    state.name = event.target.value.trim();
    update();
  });

  $('extraArgs').addEventListener('input', function (event) {
    state.extra = event.target.value;
    update();
  });

  // 数据目录/文件：一行一条「源=目标」，路径里有空格也不用引号
  function splitDataLines(value) {
    return String(value || '')
      .split(/\r?\n/)
      .map(function (line) { return line.trim(); })
      .filter(function (line) { return line.length > 0; });
  }

  $('dataDirs').addEventListener('input', function (event) {
    state.includeDataDirs = splitDataLines(event.target.value);
    update();
  });

  $('dataFiles').addEventListener('input', function (event) {
    state.includeDataFiles = splitDataLines(event.target.value);
    update();
  });

  $('optProgress').addEventListener('change', function (event) {
    state.progress = event.target.checked;
    saveSwitches();
  });

  $('optDownload').addEventListener('change', function (event) {
    state.download = event.target.checked;
    saveSwitches();
  });

  $('optSmoke').addEventListener('change', function (event) {
    state.smoke = event.target.checked;
    saveSwitches();
  });

  $('optPythonHint').addEventListener('change', function (event) {
    state.pythonHint = event.target.checked;
    saveSwitches();
  });

  $('optDegrade').addEventListener('change', function (event) {
    state.degrade = event.target.checked;
    saveSwitches();
  });

  $('optAscii').addEventListener('change', function (event) {
    state.asciiRetry = event.target.checked;
    saveSwitches();
  });

  $('optPresets').addEventListener('change', function (event) {
    state.presetsEnabled = event.target.checked;
    persistSettings();
    paintPresetVisibility();
    if (state.presetsEnabled) loadPresets();
  });

  $('settingsPresetOpen').addEventListener('click', openPresetDir);
  $('settingsPresetImport').addEventListener('click', importPreset);

  /* 开关是行为偏好：在设置页里一改就落盘，别等到下次打包才记住。
     但用户关掉「自动记住上一次项目配置」时就不写盘——那等于他连路径也不想被记住。 */
  function saveSwitches() {
    if (!bridge || !state.autoSave) return;
    bridge.invoke('write_form', { form: formOf() }).catch(function () {});
  }

  $('resetForm').addEventListener('click', function () {
    if (building) return;
    state.script = '';
    state.outDir = '';
    state.name = '';
    state.icon = '';
    state.extra = '';
    state.plugins = [];
    state.includePackages = [];
    state.includeModules = [];
    state.includeDataDirs = [];
    state.includeDataFiles = [];
    state.uacAdmin = false;
    state.uacUiaccess = false;
    state.companyName = '';
    state.productName = '';
    state.fileVersion = '';
    state.productVersion = '';
    state.copyright = '';
    state.jobs = 0;
    state.noCompression = false;
    state.lto = '';
    state.mode = 'onefile';
    state.console = 'force';
    state.progress = true;
    state.download = true;
    state.smoke = true;
    state.pythonHint = true;
    state.degrade = true;
    state.asciiRetry = false;
    $('appName').value = '';
    $('extraArgs').value = '';
    $('dataDirs').value = '';
    $('dataFiles').value = '';
    $('optProgress').checked = true;
    $('optDownload').checked = true;
    $('optSmoke').checked = true;
    $('optPythonHint').checked = true;
    $('optDegrade').checked = true;
    $('optAscii').checked = false;
    Array.prototype.forEach.call($('modeSeg').children, function (child, index) {
      child.classList.toggle('on', index === 0);
    });
    Array.prototype.forEach.call($('consoleSeg').children, function (child, index) {
      child.classList.toggle('on', index === 0);
    });
    update();
  });

  $('copyCmd').addEventListener('click', async function () {
    if (!state.script) return;
    let text = '';
    try {
      text = await bridge.invoke('preview_command', { request: request() });
    } catch (error) {
      return;
    }
    let copied = false;
    try {
      copied = await copyText(text);
    } catch (error) {
      copied = false;
    }
    // 只换文字，不动整个按钮：textContent 会把里面的图标一起清掉
    const label = $('copyCmd').querySelector('span');
    label.textContent = copied ? '已复制' : '复制失败';
    setTimeout(function () { label.textContent = '复制命令'; }, 1400);
  });

  $('startBuild').addEventListener('click', startBuild);

  $('cancelBuild').addEventListener('click', async function () {
    setStage('正在取消…');
    try {
      await bridge.invoke('cancel_build');
    } catch (error) {
      setStage('取消失败');
    }
  });

  $('openOut').addEventListener('click', async function () {
    if (!state.outDir) return;
    try {
      await bridge.invoke('open_path', { path: state.outDir });
    } catch (error) {
      showModal('打不开输出目录', String(error && error.message ? error.message : error), 'warn');
    }
  });

  $('buildAgain').addEventListener('click', function () {
    showPage('config');
  });

  $('modalClose').addEventListener('click', function () {
    hideModal();
    if (!building) showPage('config');
  });

  $('modalLog').addEventListener('click', async function () {
    try {
      await bridge.invoke('open_log');
    } catch (error) {
      $('modalBody').textContent = '打不开日志文件，详细信息见程序目录下的 nuitka-rs.log';
    }
  });

  $('modalLayer').addEventListener('click', function (event) {
    if (event.target === $('modalLayer')) {
      hideModal();
      if (!building) showPage('config');
    }
  });

  document.addEventListener('keydown', function (event) {
    if (event.key !== 'Escape') return;
    if (!$('confirmLayer').classList.contains('hidden')) {
      finishConfirm(false);
      return;
    }
    if ($('modalLayer').classList.contains('hidden')) return;
    hideModal();
    if (!building) showPage('config');
  });

  $('rescan').addEventListener('click', function () {
    reportLoaded = false;
    loadEnv();
  });

  $('envToggle').addEventListener('click', loadReport);

  $('exportDiag').addEventListener('click', async function () {
    const button = $('exportDiag');
    button.disabled = true;
    try {
      const path = await bridge.invoke('export_diagnostics');
      $('statusText').textContent = '诊断快照已保存：' + path;
    } catch (error) {
      $('statusText').textContent = '导出诊断失败，详细信息见 nuitka-rs.log';
    }
    button.disabled = false;
  });

  /* ---------------- 设置页 ---------------- */

  /* 从别处（比如打包前的 Python 提示）跳过来时也走这一套：返回按钮该回哪个页面按当前位置定 */
  function openSettingsPage() {
    // 图形模式可能改过工具链/积木显示方式，进设置前从盘上补一次最新偏好。
    refreshPrefsFromDisk();
    settingsFrom = $('pageBuild').classList.contains('hidden') ? 'config' : 'build';
    $('settingsBack').querySelector('span').textContent =
      settingsFrom === 'build' ? '返回打包进度' : '返回项目配置';
    paintSettings();
    showPage('settings');
  }

  $('openSettings').addEventListener('click', function () {
    openSettingsPage();
  });

  $('settingsBack').addEventListener('click', function () {
    showPage(settingsFrom);
  });

  // 「关于」里的官网入口：地址写死在这，后端还会按白名单再核一次
  $('openSite').addEventListener('click', async function () {
    if (!bridge) return;
    try {
      await bridge.invoke('open_url', { url: 'https://www.nulnstudio.com/home' });
    } catch (error) {
      $('aboutStatus').textContent = String(error);
    }
  });

  // 关于是独立一页：设置页底栏进，关于页底栏回设置
  $('openAbout').addEventListener('click', function () {
    showPage('about');
  });

  $('aboutBack').addEventListener('click', function () {
    showPage('settings');
  });

  /* ---------------- 人民的意见 ---------------- */

  const FEEDBACK_MAIL = 'nuln_studio0707@163.com';
  const FEEDBACK_MAIL_KEY = 'nuitka.feedback.email';

  let feedbackPreview = null;   // 进入页面时抓一次，预览按钮直接用，不再扫一遍环境
  let feedbackSentText = '';    // 发送后存档的那份完整正文，供「复制全文」
  let feedbackSentDir = '';

  function feedbackError(message) {
    const box = $('feedbackError');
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
      if (saved && !$('feedbackEmail').value) $('feedbackEmail').value = saved;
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
    if (feedbackPreview && !force) return feedbackPreview;
    const data = await bridge.invoke('feedback_preview', {
      request: { script: state.script || '', out_dir: state.outDir || '' }
    });
    feedbackPreview = data;
    paintFeedbackMeta(data);
    return data;
  }

  function showFeedbackPage() {
    loadFeedbackMail();
    clearFeedbackError();
    feedbackPreview = null;
    feedbackSentText = '';
    $('feedbackResult').classList.add('hidden');
    $('feedbackStatus').textContent = '反馈会通过 HTTPS 提交，并附上脱敏后的环境与日志副本。';
    $('feedbackEnvSummary').textContent = '正在读取环境信息…';
    $('feedbackPreviewHint').textContent = '';
    showPage('feedback');

    loadFeedbackPreview(false).catch(function () {
      $('feedbackEnvSummary').textContent = '环境信息读取失败';
      $('feedbackPreviewHint').textContent = '';
    });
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
      const sent = await bridge.invoke('send_feedback', {
        request: {
          content: content,
          email: email,
          include_env: $('optFeedbackEnv').checked,
          include_log: $('optFeedbackLog').checked,
          script: state.script || '',
          out_dir: state.outDir || ''
        }
      });
      rememberFeedbackMail(email);
      feedbackSentText = sent.text || '';
      feedbackSentDir = sent.dir || '';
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

  $('openFeedback').addEventListener('click', showFeedbackPage);

  $('feedbackBack').addEventListener('click', function () {
    showPage('settings');
  });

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
    const copied = await copyText(feedbackSentText);
    $('feedbackStatus').textContent = copied ? '反馈全文已复制到剪贴板。' : '复制失败，请打开存档文件复制。';
  });

  $('openFeedbackDir').addEventListener('click', function () {
    if (feedbackSentDir) bridge.invoke('open_path', { path: feedbackSentDir });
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
    if (!$('feedbackDoneLayer').classList.contains('hidden')) {
      closeFeedbackDone();
      return;
    }
    if ($('feedbackPreviewLayer').classList.contains('hidden')) return;
    $('feedbackPreviewLayer').classList.add('hidden');
  });

  // 改完路径就写盘并重新检测：状态条和打包用的都是这一份选择
  async function applyToolchainSetting() {
    await persistSettings();
    await loadEnv();
    paintSettings();
  }

  $('browsePython').addEventListener('click', async function () {
    if (!bridge || building) return;
    const picked = await bridge.invoke('pick_python', { title: '选择 Python 解释器' });
    if (!picked) return;
    state.pythonSetting = picked;
    $('pythonInput').value = picked;
    await applyToolchainSetting();
  });

  $('scanPython').addEventListener('click', async function () {
    if (!bridge || building) return;
    const box = $('pythonScanResult');
    box.classList.remove('hidden');
    box.textContent = '正在扫描本机 Python，并统计各自的库数量…';

    let list;
    try {
      list = await bridge.invoke('scan_pythons', {});
    } catch (error) {
      box.textContent = '扫描失败：' + String(error);
      return;
    }
    renderPythonScan(box, list || []);
  });

  /* 每行一个解释器：版本、库数量、路径。点了就填进输入框，跟「浏览」等价 */
  function renderPythonScan(box, list) {
    box.textContent = '';
    if (!list.length) {
      box.textContent = '没有找到可用的 Python。';
      return;
    }
    list.forEach(function (item) {
      const row = document.createElement('button');
      row.type = 'button';
      row.className = 'scan-row' + (item.managed ? ' warn' : '');
      row.title = item.path;

      const main = document.createElement('span');
      main.className = 'scan-main';

      const version = document.createElement('strong');
      version.textContent = 'Python ' + item.version;
      main.appendChild(version);

      const meta = document.createElement('small');
      meta.textContent = item.packages + ' 个库 · ' + item.source;
      main.appendChild(meta);

      row.appendChild(main);

      const path = document.createElement('span');
      path.className = 'scan-path';
      path.textContent = item.path;
      row.appendChild(path);

      if (item.hint) {
        const hint = document.createElement('span');
        hint.className = 'scan-hint';
        hint.textContent = item.hint;
        row.appendChild(hint);
      }

      if (item.managed) {
        const badge = document.createElement('span');
        badge.className = 'scan-badge';
        badge.textContent = '不推荐';
        row.appendChild(badge);
      }

      row.addEventListener('click', async function () {
        state.pythonSetting = item.path;
        $('pythonInput').value = item.path;
        await applyToolchainSetting();
      });

      box.appendChild(row);
    });
  }

  $('pythonInput').addEventListener('change', async function (event) {
    if (building) return;
    state.pythonSetting = event.target.value.trim();
    await applyToolchainSetting();
  });

  $('browseCompiler').addEventListener('click', async function () {
    if (!bridge || building) return;
    const picked = await bridge.invoke('pick_dir', { title: '选择编译器目录' });
    if (!picked) return;
    state.compilerSetting = picked;
    $('compilerInput').value = picked;
    await applyToolchainSetting();
  });

  $('compilerInput').addEventListener('change', async function (event) {
    if (building) return;
    state.compilerSetting = event.target.value.trim();
    await applyToolchainSetting();
  });

  $('optAutoSave').addEventListener('change', function (event) {
    state.autoSave = event.target.checked;
    persistSettings();
  });

  if ($('blockLabelMode')) {
    $('blockLabelMode').addEventListener('change', function (event) {
      state.blockLabelMode = ['native', 'chinese', 'both'].includes(event.target.value)
        ? event.target.value
        : 'both';
      persistSettings();
    });
  }

  if ($('openGraphMode')) {
    $('openGraphMode').addEventListener('click', function () {
      if (building) return;
      if (state.autoSave && bridge) {
        bridge.invoke('write_form', { form: formOf() }).catch(function () {});
      }
      if (window.NuitkaGraph && typeof window.NuitkaGraph.enterFromStandard === 'function') {
        window.NuitkaGraph.enterFromStandard();
      }
    });
  }

  $('exportConfig').addEventListener('click', async function () {
    if (!bridge) return;
    const button = $('exportConfig');
    button.disabled = true;
    try {
      const path = await bridge.invoke('export_config', {
        form: formOf(),
        python: state.pythonSetting || '',
        compiler: state.compilerSetting || ''
      });
      if (path) {
        $('settingsStatus').textContent = '已导出：' + path;
        state.formPath = path;
        $('settingsFormPath').textContent = '导出位置  ' + path;
      }
    } catch (error) {
      $('settingsStatus').textContent =
        '导出失败：' + (error && error.message ? error.message : error);
    }
    button.disabled = false;
  });

  $('importConfig').addEventListener('click', async function () {
    if (!bridge) return;
    const button = $('importConfig');
    button.disabled = true;
    try {
      const imported = await bridge.invoke('import_config');
      if (!imported) {
        button.disabled = false;
        return;
      }
      applyForm(imported.form);
      state.pythonSetting = imported.python || '';
      state.compilerSetting = imported.compiler || '';
      await persistSettings();
      await loadEnv();
      paintSettings();

      const missing = imported.missing || [];
      if (missing.length) {
        // 路径对不上就提示重选，别让整份配置白导
        $('settingsStatus').textContent =
          '已导入，但这些路径不存在，请重新选择：' + missing.join('、');
        showModal(
          '配置部分失效',
          '这些路径在这台机器上找不到：' + missing.join('、')
            + '。其余参数已应用，回到项目配置里重选这几项就行。',
          'warn'
        );
      } else {
        $('settingsStatus').textContent = '已导入配置。';
      }
      // 从打包进度页点进来的，导完还回进度页，别把人扔回配置页
      showPage(settingsFrom);
    } catch (error) {
      $('settingsStatus').textContent =
        '导入失败：' + (error && error.message ? error.message : error);
    }
    button.disabled = false;
  });

  $('presetSelect').addEventListener('change', function () {
    paintPresetHint();
    paintPresetCommandFromSelection();
  });
  $('presetApply').addEventListener('click', applyPreset);
  $('presetReset').addEventListener('click', resetPreset);
  $('presetOpen').addEventListener('click', openPresetDir);

  $('presetMetaOk').addEventListener('click', confirmPresetMeta);
  $('presetMetaCancel').addEventListener('click', closePresetMeta);
  $('presetMetaLayer').addEventListener('click', function (event) {
    if (event.target === $('presetMetaLayer')) closePresetMeta();
  });
  ['presetCompany', 'presetProduct', 'presetFileVersion', 'presetProductVersion', 'presetCopyright'].forEach(function (id) {
    $(id).addEventListener('input', function () { validatePresetMeta(false); });
  });

  /* ---------------- 窗口按钮 ---------------- */

  function paintMaximize(maximized) {
    const button = $('tb-max');
    if (!button) return;
    button.title = maximized ? '还原' : '最大化';
    button.innerHTML = maximized
      ? '<svg viewBox="0 0 10 10" width="10" height="10" aria-hidden="true"><rect x="2" y="3.4" width="4.6" height="4.6" rx="1" fill="none" stroke="currentColor" stroke-width="1.1"/><path d="M3.6 2.1h4.3v4.3" fill="none" stroke="currentColor" stroke-width="1.1"/></svg>'
      : '<svg viewBox="0 0 10 10" width="10" height="10" aria-hidden="true"><rect x="2.3" y="2.3" width="5.4" height="5.4" rx="1" fill="none" stroke="currentColor" stroke-width="1.2"/></svg>';
  }

  async function toggleMaximize() {
    if (!appWindow) return;
    try {
      const maximized = await appWindow.isMaximized();
      if (maximized) await appWindow.unmaximize();
      else await appWindow.maximize();
      paintMaximize(!maximized);
    } catch (error) {
      // 忽略：窗口状态拿不到时不影响其它操作
    }
  }

  /* ---------------- 启动 ---------------- */

  bindPrepareEvents();
  bindSegmented('modeSeg', 'mode');
  bindSegmented('consoleSeg', 'console');

  $('primary').addEventListener('click', async function () {
    if (mode === 'enter') {
      // “进入主界面”先不放大窗口，也不切页；在同一扇小窗里先让用户选择模式。
      if (window.NuitkaMode && typeof window.NuitkaMode.showChooser === 'function') {
        window.NuitkaMode.showChooser();
      }
      return;
    }
    if (mode === 'retry') {
      refreshStatus();
      return;
    }
    await prepareEnv();
  });

  $('prepare').addEventListener('click', prepareEnv);

  $('togglePrepareDetails').addEventListener('click', function () {
    setPrepareDetails(!prep.expanded);
  });

  $('pythonConfirm').addEventListener('click', function () {
    if (!state.pythonCanPrepare) return;
    finishPython(true);
  });
  $('pythonCancel').addEventListener('click', function () { finishPython(false); });
  $('msvcInstall').addEventListener('click', configureMsvc);
  $('pythonLayer').addEventListener('click', function (event) {
    if (event.target === $('pythonLayer')) finishPython(false);
  });
  document.addEventListener('keydown', function (event) {
    if (event.key !== 'Escape') return;
    if (!$('presetMetaLayer').classList.contains('hidden')) {
      event.preventDefault();
      closePresetMeta();
      return;
    }
    if (!$('pythonLayer').classList.contains('hidden')) {
      event.preventDefault();
      finishPython(false);
    }
  });

  $('confirmLayer').addEventListener('click', function (event) {
    if (event.target === $('confirmLayer')) finishConfirm(false);
  });

  if (events) {
    events.listen('build-progress', function (event) {
      if (!building) return;
      const payload = event.payload || {};
      raiseGauge(payload.percent);
      setStage(payload.stage);
    });
  }

  if (appWindow) {
    $('tb-min').addEventListener('click', function () { appWindow.minimize(); });
    $('tb-max').addEventListener('click', toggleMaximize);
    $('tb-close').addEventListener('click', function () { appWindow.close(); });

    $('titlebar').addEventListener('dblclick', function (event) {
      if (event.target.closest('.tb-btn')) return;
      toggleMaximize();
    });

    appWindow.onResized(async function () {
      try {
        paintMaximize(await appWindow.isMaximized());
      } catch (error) {
        // 忽略
      }
    });
  }

  /* ---------------- 给模式选择和图形模式用的桥 ---------------- */

  async function enterStandardMode(form, page) {
    if (!bridge) return;
    await bridge.invoke('enter_main');
    document.body.classList.remove('wizard-mode');
    if ($('wizard')) $('wizard').classList.add('hidden');
    if ($('modeChooser')) $('modeChooser').classList.add('hidden');
    if ($('graphRoot')) $('graphRoot').classList.add('hidden');
    if ($('graphCenterLayer')) $('graphCenterLayer').classList.add('hidden');
    if ($('graphDocsLayer')) $('graphDocsLayer').classList.add('hidden');
    main.classList.remove('hidden');
    showPage('config');

    if (!standardBooted) {
      standardBooted = true;
      await loadConfig();
      loadPresets();
      await loadEnv();
    } else {
      await loadEnv();
    }
    if (form) {
      applyForm(form);
      update();
      paintSettings();
    }
    paintSettings();
    if (page === 'settings') {
      openSettingsPage();
    }
  }

  function snapshotForGraph() {
    return {
      form: formOf(),
      blockLabelMode: state.blockLabelMode || 'both',
      pythonPath: state.pythonPath || '',
      ready: !!state.ready,
      python: state.python || '',
      compiler: state.compiler || '',
      pythonSetting: state.pythonSetting || '',
      compilerSetting: state.compilerSetting || '',
      autoSave: state.autoSave,
      presetsEnabled: state.presetsEnabled
    };
  }

  // 图形模式改了设置后，标准模式再打开设置页时要看到新值，不能只信内存里的旧值。
  async function refreshPrefsFromDisk() {
    if (!bridge) return;
    try {
      const config = await bridge.invoke('read_config');
      const settings = config.settings || {};
      state.autoSave = settings.auto_save_last !== false;
      state.presetsEnabled = settings.presets !== false;
      state.pythonSetting = settings.python || '';
      state.compilerSetting = settings.compiler || '';
      state.blockLabelMode = ['native', 'chinese', 'both'].includes(settings.block_label_mode)
        ? settings.block_label_mode
        : 'both';
      paintSettings();
    } catch (error) {
      // 设置读不到时保留旧值
    }
  }

  window.__nuitkaStandard = {
    enterStandard: enterStandardMode,
    snapshot: snapshotForGraph,
    applyForm: function (form) {
      applyForm(form);
      update();
      paintSettings();
    },
    openSettingsPage: openSettingsPage,
    refreshPrefs: refreshPrefsFromDisk,
    getState: function () {
      return state;
    },
  };

  function startStandard() {
    loadPresets();
    loadPythonChoices();
    refreshStatus();
  }

  if (document.readyState === 'loading') {
    window.addEventListener('DOMContentLoaded', startStandard);
  } else {
    startStandard();
  }
})();
