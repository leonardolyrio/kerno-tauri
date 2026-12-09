import { invoke } from '@tauri-apps/api/core';

const isTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
const DISMISSED_KEY = 'kerno_dismissed_alerts_v1';

function loadDismissedAlerts() {
  try {
    const raw = localStorage.getItem(DISMISSED_KEY);
    return raw ? JSON.parse(raw) : [];
  } catch {
    return [];
  }
}

function saveDismissedAlerts(ids) {
  try {
    localStorage.setItem(DISMISSED_KEY, JSON.stringify(ids));
  } catch {
    // ignore storage errors
  }
}

function createRng(seed) {
  let s = seed;
  return function () {
    s = (s * 1664525 + 1013904223) % 4294967296;
    return s / 4294967296;
  };
}

const LENS_CONFIG = {
  smart: {
    subtitle: 'Integridade SMART proporcional ao disco',
    levels: [
      { key: 'free', label: 'Livre', color: '#ebedf0' },
      { key: 'low_wear', label: 'Baixo uso', color: '#9be9a8' },
      { key: 'healthy', label: 'Saudável', color: '#40c463' },
      { key: 'peak', label: 'Íntegro 100%', color: '#216e39' },
      { key: 'warn', label: 'Desgaste', color: '#d97706' },
      { key: 'crit', label: 'Bad Block', color: '#cf222e' }
    ]
  },
  usage: {
    subtitle: 'Ocupação de espaço proporcional',
    levels: [
      { key: 'free', label: 'Livre', color: '#ebedf0' },
      { key: 'light', label: '<40%', color: '#9be9a8' },
      { key: 'medium', label: '40–75%', color: '#40c463' },
      { key: 'heavy', label: '>75%', color: '#216e39' },
      { key: 'cache', label: 'Cache/Temp', color: '#d97706' }
    ]
  },
  io: {
    subtitle: 'Atividade térmica estimada',
    levels: [
      { key: 'idle', label: 'Ocioso', color: '#ebedf0' },
      { key: 'cool', label: '35–42°C', color: '#9be9a8' },
      { key: 'warm', label: '43–52°C', color: '#40c463' },
      { key: 'hot', label: '53–62°C', color: '#d97706' },
      { key: 'throttle', label: '>62°C', color: '#cf222e' }
    ]
  }
};

const state = {
  activeView: 'home',
  selectedDriveId: null,
  homeDiskFilter: 'all', // 'all' (excludes USB) or drive.id
  lens: 'smart',
  filterKey: null,
  selectedSlotIndex: null,
  logFilter: 'all',
  isAdmin: false,
  systemData: null,
  extendedData: null,
  drives: [],
  driveSlots: {},
  cleanupItems: [],
  cleanupLogs: [],
  activePowerPlan: 'balanced',
  optimizations: [],
  logsReport: { minidumpCount: 0, entries: [] },
  services: [],
  dismissedAlerts: loadDismissedAlerts(),
  liveTimer: null,
  isPollingLive: false
};

function generateSlotsForDrive(drive, idx) {
  const rng = createRng((idx + 1) * 137);
  const totalSlots = 416;
  const usedRatio = drive.totalGb > 0 ? drive.usedGb / drive.totalGb : 0;
  const slots = [];

  for (let i = 0; i < totalSlots; i++) {
    const isUsed = i < Math.round(totalSlots * usedRatio);
    const r = rng();

    let smartKey = 'free';
    if (isUsed) {
      if (drive.status === 'critical' && r < 0.05) smartKey = 'crit';
      else if (drive.status !== 'healthy' && r < 0.14) smartKey = 'warn';
      else if (r < 0.3) smartKey = 'low_wear';
      else if (r < 0.68) smartKey = 'healthy';
      else smartKey = 'peak';
    }

    let usageKey = 'free';
    if (isUsed) {
      if (r < 0.1) usageKey = 'cache';
      else if (r < 0.35) usageKey = 'light';
      else if (r < 0.7) usageKey = 'medium';
      else usageKey = 'heavy';
    }

    const baseTemp = drive.temp;
    let ioKey = 'idle';
    if (isUsed && baseTemp !== null) {
      const tempOffset = baseTemp + Math.round((rng() - 0.35) * 16);
      if (tempOffset > 62) ioKey = 'throttle';
      else if (tempOffset > 52) ioKey = 'hot';
      else if (tempOffset > 42) ioKey = 'warm';
      else ioKey = 'cool';
    } else if (isUsed) {
      ioKey = r < 0.5 ? 'cool' : 'warm';
    }

    slots.push({
      index: i,
      smartKey,
      usageKey,
      ioKey,
      location: isUsed
        ? `${drive.letter} (${drive.usagePercent}% ocupado · representação visual)`
        : `${drive.letter} (Espaço livre)`
    });
  }
  return slots;
}

function buildFallbackData() {
  return {
    systemScan: {
      cpu: { brand: 'Intel Xeon E3-1230 V2 (Preview)', physicalCores: 4, logicalThreads: 8, usagePercent: 24.5, frequencyMhz: 3300 },
      memory: { totalGb: 16, usedGb: 9.2, usagePercent: 57.5 },
      system: { hostname: 'DESKTOP-PREVIEW', osName: 'Windows 11', osVersion: '26300', uptimeSeconds: 39600 },
      disks: [
        { id: 'disk-0', letter: 'C:\\', name: 'Sistema SSD', fileSystem: 'NTFS', kind: 'SSD', totalGb: 153.3, usedGb: 134.5, freeGb: 18.8, usagePercent: 87.8, isRemovable: false },
        { id: 'disk-1', letter: 'D:\\', name: 'Dados HDD', fileSystem: 'NTFS', kind: 'HDD', totalGb: 931.5, usedGb: 653.9, freeGb: 277.6, usagePercent: 70.2, isRemovable: false },
        { id: 'disk-2', letter: 'F:\\', name: 'Kingston DataTraveler 3.0', fileSystem: 'NTFS', kind: 'Disco', totalGb: 931.5, usedGb: 228.2, freeGb: 703.3, usagePercent: 24.5, isRemovable: true }
      ]
    },
    extended: {
      isAdmin: false,
      gpu: { name: 'NVIDIA GeForce GTX 1650', vramGb: 4, driverVersion: '32.0.16.2140', tempCelsius: 44, usagePercent: 6 },
      motherboard: { manufacturer: 'INTEL Corporation', product: 'B75', biosVersion: '4.6.5', cpuTempCelsius: null },
      smartDrives: [
        { deviceId: '0', friendlyName: 'WDC WDS240G2G0A', busType: 'SATA', mediaType: 'SSD', healthPercent: 100, status: 'healthy', statusLabel: 'Saudável', tempCelsius: null, attributes: [{ id: '01', name: 'Health Status', raw: 'Healthy', status: 'ok' }] },
        { deviceId: '1', friendlyName: 'ST1000DM010', busType: 'SATA', mediaType: 'HDD', healthPercent: 100, status: 'healthy', statusLabel: 'Saudável', tempCelsius: null, attributes: [{ id: '01', name: 'Health Status', raw: 'Healthy', status: 'ok' }] },
        { deviceId: '2', friendlyName: 'Kingston DataTraveler 3.0', busType: 'USB', mediaType: 'Unspecified', healthPercent: 100, status: 'healthy', statusLabel: 'Saudável', tempCelsius: null, attributes: [{ id: '01', name: 'Health Status', raw: 'Healthy', status: 'ok' }] }
      ],
      driveLetterMap: [{ letter: 'C:\\', deviceId: '0' }, { letter: 'D:\\', deviceId: '1' }, { letter: 'F:\\', deviceId: '2' }]
    },
    cleanup: [
      { id: 'win-temp', name: 'Arquivos Temporários do Windows', path: 'C:\\Windows\\Temp', desc: 'Arquivos temporários seguros.', sizeGb: 4.2, sizeBytes: 4509715660 }
    ],
    optimizationsPayload: {
      activePowerPlan: 'balanced',
      items: [
        { id: 'hibernation', name: 'Desativar Hibernação (hiberfil.sys)', desc: 'Libera espaço em C:\\ mantendo Suspender ativo.', cmd: 'powercfg /hibernate off', spaceGb: 12.8, enabled: true }
      ]
    },
    logs: {
      minidumpCount: 0,
      entries: [
        {
          id: 'evt-bsod-0x0000013a-19/11/2026 21:41',
          category: 'bsod',
          severity: 'crit',
          date: '19/11/2026 21:41',
          title: 'Tela Azul (BSOD) — KERNEL_MODE_HEAP_CORRUPTION',
          code: '0x0000013a · BugCheck 1001',
          culprit: 'Driver em modo kernel / memória corrompida',
          summary: 'Modo preview: ao rodar no Windows, exibe os eventos reais do Event Viewer.',
          fix: 'Atualize drivers de rede, vídeo e chipset.'
        }
      ]
    },
    services: [
      { name: 'proc:jellyfin', displayName: 'Jellyfin Media Server', status: 'Running', kind: 'process', canPause: false },
      { name: 'Tailscale', displayName: 'Tailscale VPN', status: 'Running', kind: 'service', canPause: false }
    ]
  };
}

async function pollLiveMetrics() {
  if (state.isPollingLive || !state.systemData) return;
  state.isPollingLive = true;

  try {
    let live;
    if (isTauri) {
      live = await invoke('poll_live_metrics');
    } else {
      live = {
        cpuUsagePercent: Number((Math.random() * 20 + 15).toFixed(1)),
        cpuFrequencyMhz: 3300,
        ramUsedGb: Number((9 + Math.random() * 0.6).toFixed(1)),
        ramTotalGb: 16,
        ramUsagePercent: Number((56 + Math.random() * 4).toFixed(1)),
        gpuTempCelsius: Math.floor(42 + Math.random() * 5),
        gpuUsagePercent: Math.floor(2 + Math.random() * 8)
      };
    }

    state.systemData.cpu.usagePercent = live.cpuUsagePercent;
    state.systemData.cpu.frequencyMhz = live.cpuFrequencyMhz || state.systemData.cpu.frequencyMhz;
    state.systemData.memory.usedGb = live.ramUsedGb;
    state.systemData.memory.usagePercent = live.ramUsagePercent;

    if (state.extendedData?.gpu) {
      if (live.gpuTempCelsius !== null && live.gpuTempCelsius !== undefined) {
        state.extendedData.gpu.tempCelsius = live.gpuTempCelsius;
      }
      if (live.gpuUsagePercent !== null && live.gpuUsagePercent !== undefined) {
        state.extendedData.gpu.usagePercent = live.gpuUsagePercent;
      }
    }
    if (state.extendedData?.motherboard && live.cpuTempCelsius !== null && live.cpuTempCelsius !== undefined) {
      state.extendedData.motherboard.cpuTempCelsius = live.cpuTempCelsius;
    }

    renderHeaderAndKpis();
  } catch {
    // ignore transient poll errors
  } finally {
    state.isPollingLive = false;
  }
}

async function runFullScan() {
  const btn = document.getElementById('runScanBtn');
  const progress = document.getElementById('scanProgressWrap');
  const btnText = document.getElementById('scanBtnText');

  btn.disabled = true;
  btnText.textContent = 'Verificando...';
  progress.classList.remove('hidden');

  try {
    let sysScan, ext, cleanupTargets, optPayload, logs, services;

    if (isTauri) {
      [sysScan, ext, cleanupTargets, optPayload, logs, services] = await Promise.all([
        invoke('scan_system'),
        invoke('scan_extended_telemetry'),
        invoke('scan_cleanup_targets'),
        invoke('get_optimizations_status'),
        invoke('scan_system_logs'),
        invoke('list_background_services')
      ]);
    } else {
      const fb = buildFallbackData();
      sysScan = fb.systemScan;
      ext = fb.extended;
      cleanupTargets = fb.cleanup;
      optPayload = fb.optimizationsPayload;
      logs = fb.logs;
      services = fb.services;
    }

    state.systemData = sysScan;
    state.extendedData = ext;
    state.isAdmin = Boolean(ext.isAdmin);
    state.cleanupItems = cleanupTargets.map((t) => ({
      ...t,
      checked: t.sizeGb > 0.05,
      cleaned: false
    }));
    state.activePowerPlan = optPayload.activePowerPlan || 'balanced';
    state.optimizations = optPayload.items || [];
    state.logsReport = logs;
    state.services = services || [];

    const letterToDiskId = new Map((ext.driveLetterMap || []).map((m) => [m.letter.toUpperCase(), m.deviceId]));
    const smartById = new Map((ext.smartDrives || []).map((s) => [String(s.deviceId), s]));

    state.drives = sysScan.disks.map((d, idx) => {
      const mappedId = letterToDiskId.get(d.letter.toUpperCase());
      const smartMatch = (mappedId && smartById.get(String(mappedId))) || ext.smartDrives[idx] || null;
      const busType = smartMatch ? smartMatch.busType : d.kind;
      const isUsb = Boolean(d.isRemovable) || busType.toUpperCase() === 'USB';

      return {
        ...d,
        isUsb,
        physicalDiskId: mappedId || (smartMatch ? smartMatch.deviceId : '—'),
        model: smartMatch ? smartMatch.friendlyName : d.name,
        busType,
        temp: smartMatch && smartMatch.tempCelsius !== null && smartMatch.tempCelsius !== undefined ? smartMatch.tempCelsius : null,
        healthPct: smartMatch ? smartMatch.healthPercent : 100,
        status: smartMatch ? smartMatch.status : 'healthy',
        statusLabel: smartMatch ? smartMatch.statusLabel : 'Saudável',
        smart: smartMatch ? smartMatch.attributes : [
          { id: '01', name: 'Status Geral', raw: 'Operacional', status: 'ok' }
        ]
      };
    });

    if (!state.selectedDriveId && state.drives.length > 0) {
      state.selectedDriveId = state.drives[0].id;
    }

    state.drives.forEach((d, idx) => {
      state.driveSlots[d.id] = generateSlotsForDrive(d, idx);
    });

    const now = new Date().toLocaleTimeString('pt-BR', { hour: '2-digit', minute: '2-digit', second: '2-digit' });
    state.cleanupLogs.unshift(`[${now}] Verificação completa: ${state.drives.length} partição(ões) e ${logs.entries.length} evento(s) lidos.`);

    const banner = document.getElementById('initialLoadingBanner');
    if (banner) banner.classList.add('hidden');

    renderAll();
    showToast('Verificação concluída.');
  } catch (err) {
    showToast(`Erro no scan: ${err}`);
  } finally {
    btn.disabled = false;
    btnText.textContent = 'Verificar novamente';
    progress.classList.add('hidden');
  }
}

function buildAiPromptReport() {
  if (!state.systemData || !state.extendedData) return '';
  const { cpu, memory, system } = state.systemData;
  const { gpu, motherboard } = state.extendedData;
  const uptimeHours = Math.floor(system.uptimeSeconds / 3600);

  const lines = [
    'Abaixo está o diagnóstico completo do meu PC gerado pelo **Kerno**. Analise os dados e me diga:',
    '1. Se o hardware, temperaturas e discos (SMART) estão saudáveis ou se há algum risco/gargalo.',
    '2. O que causou as Telas Azuis (BSOD) ou eventos de erro listados e o que devo fazer na prática.',
    '3. Se há alguma otimização ou limpeza recomendada.',
    '',
    '## 1. Hardware & Sistema',
    `- **Hostname / SO:** ${system.hostname} · ${system.osName} ${system.osVersion} (Uptime: ${uptimeHours}h · Admin: ${state.isAdmin ? 'Sim' : 'Não'})`,
    `- **CPU:** ${cpu.brand} (${cpu.physicalCores}C/${cpu.logicalThreads}T · ${cpu.usagePercent}% uso · ${(cpu.frequencyMhz / 1000).toFixed(2)} GHz${motherboard.cpuTempCelsius ? ` · ${motherboard.cpuTempCelsius}°C` : ''})`,
    `- **GPU:** ${gpu.name} (VRAM: ${gpu.vramGb} GB · Driver: ${gpu.driverVersion}${gpu.tempCelsius ? ` · ${gpu.tempCelsius}°C` : ''})`,
    `- **RAM:** ${memory.usedGb} / ${memory.totalGb} GB (${memory.usagePercent}%)`,
    `- **Placa-mãe / BIOS:** ${motherboard.manufacturer} ${motherboard.product} (BIOS ${motherboard.biosVersion})`,
    '',
    '## 2. Discos & Saúde (SMART)'
  ];

  state.drives.forEach((d) => {
    const tempStr = d.temp !== null ? `${d.temp}°C` : 'Indisponível (requer Admin)';
    lines.push(`- **${d.letter} ${d.model}** (Disco #${d.physicalDiskId} · ${d.busType} · ${d.fileSystem}) — ${d.usedGb}/${d.totalGb} GB (${d.usagePercent}% usado, ${d.freeGb} GB livre) · Saúde: **${d.healthPct}% (${d.statusLabel})** · Temp: ${tempStr}`);
    d.smart.forEach((attr) => {
      lines.push(`  - [${attr.id}] ${attr.name}: ${attr.raw} (${attr.status.toUpperCase()})`);
    });
  });

  lines.push('', '## 3. Otimizações Básicas');
  lines.push(`- **Plano de Energia:** ${state.activePowerPlan}`);
  state.optimizations.forEach((o) => {
    lines.push(`- **${o.name}:** ${o.enabled ? 'Ativado' : 'Desativado'}`);
  });

  lines.push('', '## 4. Logs do Sistema & Telas Azuis (BSOD)');
  lines.push(`- **Minidumps em C:\\Windows\\Minidump:** ${state.logsReport.minidumpCount}`);
  if (state.logsReport.entries.length === 0) {
    lines.push('- Nenhum erro crítico recente registrado.');
  } else {
    state.logsReport.entries.forEach((e) => {
      lines.push(`- **[${e.date}] ${e.title}** (${e.code}) — Origem provável: ${e.culprit}`);
      lines.push(`  - Detalhe: ${e.summary}`);
    });
  }

  return lines.join('\n');
}

function buildLogsAiPrompt() {
  const entries = state.logsReport.entries || [];
  const lines = [
    'Abaixo estão os logs de erro e Telas Azuis (BSOD) coletados pelo **Kerno** no meu Windows. Analise o que causou esses erros e o que devo fazer passo a passo para resolver:',
    '',
    `- **Minidumps em C:\\Windows\\Minidump:** ${state.logsReport.minidumpCount}`,
    ''
  ];
  if (entries.length === 0) {
    lines.push('- Nenhum evento crítico encontrado.');
  } else {
    entries.forEach((e) => {
      lines.push(`- **[${e.date}] ${e.title}** (${e.code})`);
      lines.push(`  - Origem provável: ${e.culprit}`);
      lines.push(`  - Mensagem: ${e.summary}`);
    });
  }
  return lines.join('\n');
}

function copyTextSafe(text, successMsg) {
  if (navigator.clipboard && navigator.clipboard.writeText) {
    navigator.clipboard.writeText(text).then(() => showToast(successMsg)).catch(() => fallbackCopy(text, successMsg));
  } else {
    fallbackCopy(text, successMsg);
  }
}

function fallbackCopy(text, successMsg) {
  const ta = document.createElement('textarea');
  ta.value = text;
  ta.style.position = 'fixed';
  ta.style.opacity = '0';
  document.body.appendChild(ta);
  ta.select();
  try {
    document.execCommand('copy');
    showToast(successMsg);
  } catch {
    showToast('Não foi possível copiar automaticamente.');
  }
  document.body.removeChild(ta);
}

function getActiveDrive() {
  return state.drives.find((d) => d.id === state.selectedDriveId) || state.drives[0];
}

function getSlotLevelKey(slot) {
  if (state.lens === 'smart') return slot.smartKey;
  if (state.lens === 'usage') return slot.usageKey;
  return slot.ioKey;
}

function getLevelMeta(key) {
  return LENS_CONFIG[state.lens].levels.find((l) => l.key === key) || LENS_CONFIG[state.lens].levels[0];
}

function renderHeaderAndKpis() {
  if (!state.systemData || !state.extendedData) return;
  const { cpu, memory, system } = state.systemData;
  const { gpu, motherboard } = state.extendedData;

  const now = new Date().toLocaleTimeString('pt-BR', { hour: '2-digit', minute: '2-digit', second: '2-digit' });
  document.getElementById('hostHeaderMeta').innerHTML = `${system.hostname} · ${system.osName} ${system.osVersion} · <span id="lastScanTime" class="text-[var(--ink)]">${now}</span>`;

  const adminBtn = document.getElementById('adminBtn');
  const adminText = document.getElementById('adminBtnText');
  if (state.isAdmin) {
    adminBtn.disabled = true;
    adminBtn.className = 'inline-flex min-h-[36px] items-center gap-1.5 rounded-[4px] border border-[var(--line)] bg-[var(--surface-alt)] px-2.5 text-xs font-medium text-[var(--ok)]';
    adminText.textContent = 'Admin ✓';
  } else {
    adminBtn.disabled = false;
    adminBtn.className = 'inline-flex min-h-[36px] items-center gap-1.5 rounded-[4px] border border-[var(--line-strong)] bg-[var(--surface)] px-2.5 text-xs font-medium text-[var(--ink)] transition hover:bg-[var(--surface-alt)]';
    adminText.textContent = 'Abrir como Admin';
  }

  const cpuTempStr = motherboard.cpuTempCelsius ? `${motherboard.cpuTempCelsius}°C` : '—';
  const cpuMetaStr = `${(cpu.frequencyMhz / 1000).toFixed(2)} GHz · ${cpu.physicalCores}C/${cpu.logicalThreads}T`;
  const gpuTempStr = gpu.tempCelsius !== null && gpu.tempCelsius !== undefined ? `${gpu.tempCelsius}°C` : '—';
  const gpuUsageVal = gpu.usagePercent ?? 0;
  const uptimeHours = Math.floor(system.uptimeSeconds / 3600);

  // Compact strip
  document.getElementById('cpuNameText').textContent = cpu.brand;
  document.getElementById('cpuTempBadge').textContent = cpuTempStr;
  document.getElementById('cpuUsageText').textContent = `${cpu.usagePercent}% uso · ${cpuMetaStr}`;
  document.getElementById('gpuNameText').textContent = gpu.name;
  document.getElementById('gpuTempBadge').textContent = gpuTempStr;
  document.getElementById('gpuUsageText').textContent = `${gpuUsageVal}% uso · VRAM ${gpu.vramGb} GB`;
  document.getElementById('ramTotalText').textContent = `${memory.totalGb} GB RAM`;
  document.getElementById('ramPctBadge').textContent = `${memory.usagePercent}% em uso`;
  document.getElementById('ramUsageText').textContent = `${memory.usedGb} / ${memory.totalGb} GB`;
  document.getElementById('uptimeBadge').textContent = `Uptime ${uptimeHours}h`;
  document.getElementById('moboNameText').textContent = `${motherboard.manufacturer} ${motherboard.product}`;
  document.getElementById('moboMetaText').textContent = `BIOS ${motherboard.biosVersion}`;

  // Home large cards
  document.getElementById('homeCpuTemp').textContent = cpuTempStr;
  document.getElementById('homeCpuName').textContent = cpu.brand;
  document.getElementById('homeCpuUsage').textContent = `${cpu.usagePercent}%`;
  document.getElementById('homeCpuMeta').textContent = cpuMetaStr;

  document.getElementById('homeGpuTemp').textContent = gpuTempStr;
  document.getElementById('homeGpuName').textContent = gpu.name;
  document.getElementById('homeGpuUsage').textContent = `${gpuUsageVal}%`;
  document.getElementById('homeGpuMeta').textContent = `VRAM ${gpu.vramGb} GB · Driver ${gpu.driverVersion}`;

  document.getElementById('homeRamPct').textContent = `${memory.usagePercent}%`;
  document.getElementById('homeRamTotal').textContent = `${memory.totalGb} GB Instalados`;
  document.getElementById('homeRamUsed').textContent = `${memory.usedGb} GB`;
  document.getElementById('homeRamMeta').textContent = `${(memory.totalGb - memory.usedGb).toFixed(1)} GB disponíveis`;

  document.getElementById('homeUptime').textContent = `Uptime ${uptimeHours}h`;
  document.getElementById('homeMoboName').textContent = `${motherboard.manufacturer} ${motherboard.product}`;
  document.getElementById('homeOsName').textContent = `${system.osName} ${system.osVersion}`;
  document.getElementById('homeMoboMeta').textContent = `BIOS ${motherboard.biosVersion} · ${system.hostname}`;
}

function renderHomeDiskDonut() {
  const btnsEl = document.getElementById('homeDiskFilterBtns');
  const buttons = [
    { id: 'all', label: 'Todos (sem USB)' },
    ...state.drives.map((d) => ({ id: d.id, label: d.letter.replace('\\', '') + (d.isUsb ? ' (USB)' : '') }))
  ];

  btnsEl.innerHTML = buttons.map((b) => {
    const active = state.homeDiskFilter === b.id;
    return `<button type="button" data-home-disk="${b.id}" class="home-disk-btn rounded-[4px] border px-2 py-1 text-[11px] font-medium transition ${
      active
        ? 'border-[var(--ink)] bg-[var(--ink)] text-white'
        : 'border-[var(--line-strong)] bg-[var(--surface)] text-[var(--muted)] hover:text-[var(--ink)]'
    }">${b.label}</button>`;
  }).join('');

  btnsEl.querySelectorAll('.home-disk-btn').forEach((btn) => {
    btn.addEventListener('click', () => {
      state.homeDiskFilter = btn.dataset.homeDisk;
      renderHomeDiskDonut();
    });
  });

  let totalGb = 0;
  let usedGb = 0;
  let freeGb = 0;
  let title = '';
  let sub = '';

  if (state.homeDiskFilter === 'all') {
    const internal = state.drives.filter((d) => !d.isUsb);
    const list = internal.length ? internal : state.drives;
    list.forEach((d) => {
      totalGb += d.totalGb;
      usedGb += d.usedGb;
      freeGb += d.freeGb;
    });
    title = `Todos os discos internos (${list.length})`;
    sub = list.map((d) => d.letter.replace('\\', '')).join(' + ');
  } else {
    const d = state.drives.find((x) => x.id === state.homeDiskFilter) || state.drives[0];
    if (d) {
      totalGb = d.totalGb;
      usedGb = d.usedGb;
      freeGb = d.freeGb;
      title = `${d.letter} ${d.model}`;
      sub = `${d.busType} · ${d.fileSystem}`;
    }
  }

  const pct = totalGb > 0 ? Math.round((usedGb / totalGb) * 1000) / 10 : 0;
  const circumference = 2 * Math.PI * 68; // ~427.25
  const offset = circumference * (1 - pct / 100);

  const arc = document.getElementById('homeDonutUsedArc');
  arc.style.strokeDashoffset = offset.toFixed(2);
  arc.style.stroke = pct >= 90 ? '#b42318' : pct >= 80 ? '#d97706' : '#216e39';

  document.getElementById('homeDonutPct').textContent = `${Math.round(pct)}%`;
  document.getElementById('homeDonutTitle').textContent = title;
  document.getElementById('homeDonutSub').textContent = sub;
  const formatStorageSize = (gb, roundCapacity = false) => {
    if (gb >= 1000) {
      const tb = gb / 1024;
      if (roundCapacity) {
        const rounded = Math.round(tb * 10) / 10;
        return Number.isInteger(rounded) ? `${rounded} TB` : `${rounded.toFixed(1)} TB`;
      }
      return `${tb.toFixed(2)} TB`;
    }
    return `${gb.toFixed(1)} GB`;
  };

  document.getElementById('homeDonutUsedGb').textContent = formatStorageSize(usedGb);
  document.getElementById('homeDonutFreeGb').textContent = formatStorageSize(freeGb);
  document.getElementById('homeDonutTotalGb').textContent = formatStorageSize(totalGb, true);
}

function renderHomeServices() {
  const list = document.getElementById('homeServicesList');
  if (!state.services || state.services.length === 0) {
    list.innerHTML = '<p class="py-6 text-xs text-[var(--muted)]">Nenhum serviço monitorado (Jellyfin, Tailscale, Docker, Syncthing, Parsec, etc.) detectado neste PC.</p>';
    return;
  }

  list.innerHTML = state.services.map((svc) => {
    const isRunning = svc.status === 'Running';
    const isPaused = svc.status === 'Paused';
    const badgeClass = isRunning
      ? 'bg-[#146c43]/10 text-[var(--ok)]'
      : isPaused
      ? 'bg-[#8a5300]/10 text-[var(--warn)]'
      : 'bg-[var(--surface-alt)] text-[var(--muted)]';
    const statusLabel = isRunning ? 'Rodando' : isPaused ? 'Pausado' : 'Parado';

    const cleanName = svc.name.replace(/^(proc:|user:)/, '');
    const kindLabel = svc.kind === 'process'
      ? 'App em 2º plano'
      : svc.kind === 'user_service'
      ? 'Serviço do usuário'
      : 'Serviço do sistema';

    return `
      <div class="flex flex-wrap items-center justify-between gap-2 py-3">
        <div class="min-w-0">
          <div class="flex items-center gap-2">
            <span class="truncate text-xs font-semibold text-[var(--ink)]">${svc.displayName}</span>
            <span class="mono rounded-[3px] px-1.5 py-0.5 text-[10px] font-medium ${badgeClass}">${statusLabel}</span>
          </div>
          <p class="mono mt-0.5 text-[11px] text-[var(--muted)]">${cleanName} · ${kindLabel}</p>
        </div>
        <div class="flex items-center gap-1.5">
          ${isRunning
            ? `${svc.canPause ? `<button type="button" data-svc="${svc.name}" data-act="pause" class="svc-act-btn rounded-[4px] border border-[var(--line-strong)] bg-[var(--surface)] px-2 py-1 text-[11px] font-medium text-[var(--ink)] transition hover:bg-[var(--surface-alt)]">Pausar</button>` : ''}
               <button type="button" data-svc="${svc.name}" data-act="stop" class="svc-act-btn rounded-[4px] border border-[var(--line-strong)] bg-[var(--surface)] px-2 py-1 text-[11px] font-medium text-[var(--crit)] transition hover:bg-[var(--surface-alt)]">Parar</button>`
            : `<button type="button" data-svc="${svc.name}" data-act="start" class="svc-act-btn rounded-[4px] border border-[var(--line-strong)] bg-[var(--surface)] px-2 py-1 text-[11px] font-medium text-[var(--ok)] transition hover:bg-[var(--surface-alt)]">Iniciar</button>`
          }
          <button type="button" data-svc="${svc.name}" data-act="restart" class="svc-act-btn rounded-[4px] border border-[var(--line-strong)] bg-[var(--surface)] px-2 py-1 text-[11px] font-medium text-[var(--ink)] transition hover:bg-[var(--surface-alt)]">Reiniciar</button>
        </div>
      </div>
    `;
  }).join('');

  list.querySelectorAll('.svc-act-btn').forEach((btn) => {
    btn.addEventListener('click', async () => {
      const name = btn.dataset.svc;
      const action = btn.dataset.act;
      if (isTauri) {
        setBusy(true, `Executando '${action}' em ${name}...`);
        try {
          const msg = await invoke('control_service', { name, action });
          state.services = await invoke('list_background_services');
          renderHomeServices();
          showToast(msg);
        } catch (err) {
          showToast(String(err));
        } finally {
          setBusy(false);
        }
      } else {
        const svc = state.services.find((s) => s.name === name);
        if (svc) {
          svc.status = action === 'stop' ? 'Stopped' : action === 'pause' ? 'Paused' : 'Running';
          renderHomeServices();
          showToast(`Preview: ${name} -> ${svc.status}`);
        }
      }
    });
  });
}

function renderDriveTabs() {
  const totalTb = state.drives.reduce((acc, d) => acc + d.totalGb, 0) / 1000;
  document.getElementById('drivesCountTitle').textContent = `Unidades Detectadas (${state.drives.length})`;
  document.getElementById('drivesTotalSpace').textContent = `${totalTb.toFixed(1)} TB total`;

  const container = document.getElementById('driveTabs');
  container.innerHTML = state.drives.map((d) => {
    const isActive = d.id === state.selectedDriveId;
    const statusColor = {
      healthy: 'text-[var(--ok)]',
      warning: 'text-[var(--warn)]',
      critical: 'text-[var(--crit)]'
    }[d.status];
    const tempDisplay = d.temp !== null ? `${d.temp}°C` : '—°C';

    return `
      <button type="button" data-drive-id="${d.id}"
        class="drive-tab-btn flex w-full items-center justify-between gap-2 px-2 py-2.5 text-left transition ${
          isActive ? 'bg-[var(--surface-alt)] font-medium' : 'hover:bg-[var(--surface-alt)]/60'
        }">
        <div class="min-w-0">
          <div class="flex items-center gap-2">
            <span class="mono text-xs font-semibold text-[var(--ink)]">${d.letter}</span>
            <span class="truncate text-xs text-[var(--ink)]">${d.model}</span>
          </div>
          <p class="mono mt-0.5 text-[11px] text-[var(--muted)]">Disco #${d.physicalDiskId} · ${d.busType} · ${d.usagePercent}% · ${tempDisplay}</p>
        </div>
        <div class="shrink-0 text-right">
          <span class="mono text-xs font-semibold ${statusColor}">${d.healthPct}%</span>
          <p class="text-[11px] ${statusColor}">${d.statusLabel}</p>
        </div>
      </button>
    `;
  }).join('');

  container.querySelectorAll('.drive-tab-btn').forEach((btn) => {
    btn.addEventListener('click', () => {
      state.selectedDriveId = btn.dataset.driveId;
      state.filterKey = null;
      state.selectedSlotIndex = null;
      renderAll();
    });
  });
}

function renderLensButtons() {
  document.querySelectorAll('.lens-btn').forEach((btn) => {
    const active = btn.dataset.lens === state.lens;
    btn.className = `lens-btn rounded-[3px] px-2.5 py-1 text-xs font-medium transition ${
      active ? 'bg-[var(--surface)] text-[var(--ink)] shadow-sm' : 'text-[var(--muted)] hover:text-[var(--ink)]'
    }`;
  });
}

function renderStorageBar() {
  const drive = getActiveDrive();
  if (!drive) return;

  document.getElementById('driveCapacityTitle').textContent = `${drive.letter} ${drive.model} (${drive.totalGb} GB)`;
  document.getElementById('driveInterfaceBadge').textContent = `Disco #${drive.physicalDiskId} · ${drive.busType} · ${drive.fileSystem}`;
  document.getElementById('driveUsedLabel').textContent = `${drive.usedGb} GB`;
  document.getElementById('driveFreeLabel').textContent = `${drive.freeGb} GB`;

  const bar = document.getElementById('usageSegmentedBar');
  bar.innerHTML = `<div style="width:${drive.usagePercent}%;background-color:#216e39" class="h-full"></div>`;

  document.getElementById('usageBreakdownLegend').innerHTML = `
    <span>Usado: <strong class="mono font-medium text-[var(--ink)]">${drive.usedGb} GB (${drive.usagePercent}%)</strong></span>
    <span>Livre: <strong class="mono font-medium text-[var(--ok)]">${drive.freeGb} GB</strong></span>
  `;
}

function renderGridAndLegend() {
  const drive = getActiveDrive();
  if (!drive) return;
  const slots = state.driveSlots[drive.id] || [];
  const lensMeta = LENS_CONFIG[state.lens];

  document.getElementById('gridLensSubtitle').textContent = lensMeta.subtitle;

  const legendEl = document.getElementById('gridLegend');
  legendEl.innerHTML = lensMeta.levels.map((lvl) => {
    const isFiltered = state.filterKey === lvl.key;
    return `
      <button type="button" data-filter-key="${lvl.key}"
        class="legend-filter-btn inline-flex items-center gap-1 rounded-[3px] border px-1.5 py-0.5 transition ${
          isFiltered ? 'border-[var(--accent)] bg-[var(--surface-alt)] font-medium text-[var(--ink)]' : 'border-transparent hover:border-[var(--line)]'
        }">
        <span class="h-2.5 w-2.5 rounded-[2px] border border-black/10" style="background-color:${lvl.color}"></span>
        <span>${lvl.label}</span>
      </button>
    `;
  }).join('');

  legendEl.querySelectorAll('.legend-filter-btn').forEach((btn) => {
    btn.addEventListener('click', () => {
      const key = btn.dataset.filterKey;
      state.filterKey = state.filterKey === key ? null : key;
      renderGridAndLegend();
    });
  });

  const gridEl = document.getElementById('slotGrid');
  gridEl.innerHTML = slots.map((slot) => {
    const key = getSlotLevelKey(slot);
    const meta = getLevelMeta(key);
    const dimmed = state.filterKey && state.filterKey !== key ? 'is-dimmed' : '';
    const selected = state.selectedSlotIndex === slot.index ? 'is-selected' : '';
    return `<button type="button" class="slot-cell ${dimmed} ${selected}" data-slot-index="${slot.index}" style="background-color:${meta.color}" aria-label="Slot ${slot.index + 1}: ${meta.label}"></button>`;
  }).join('');

  gridEl.querySelectorAll('.slot-cell').forEach((cell) => {
    const idx = Number(cell.dataset.slotIndex);
    cell.addEventListener('mouseenter', () => {
      if (state.selectedSlotIndex === null) updateInspector(slots[idx], false);
    });
    cell.addEventListener('click', () => {
      state.selectedSlotIndex = state.selectedSlotIndex === idx ? null : idx;
      renderGridAndLegend();
      if (state.selectedSlotIndex !== null) updateInspector(slots[idx], true);
      else resetInspector();
    });
  });
}

function updateInspector(slot, isPinned) {
  const drive = getActiveDrive();
  const key = getSlotLevelKey(slot);
  const meta = getLevelMeta(key);
  document.getElementById('inspectorColorDot').style.backgroundColor = meta.color;
  document.getElementById('inspectorTitle').textContent = `Bloco #${slot.index + 1}/416 · ${meta.label}${isPinned ? ' [Fixado]' : ''}`;
  document.getElementById('inspectorDesc').textContent = slot.location;
  const tempStr = drive.temp !== null ? `${drive.temp}°C` : 'Temp: requer Admin';
  document.getElementById('inspectorMetrics').innerHTML = `
    <span>${tempStr}</span>
    <span>Saúde disco: ${drive.healthPct}%</span>
  `;
}

function resetInspector() {
  document.getElementById('inspectorColorDot').style.backgroundColor = '#216e39';
  document.getElementById('inspectorTitle').textContent = 'Passe o mouse ou clique em um bloco';
  document.getElementById('inspectorDesc').textContent = 'Representação visual proporcional ao espaço usado e saúde SMART do disco.';
  document.getElementById('inspectorMetrics').innerHTML = '';
}

function renderSmartTable() {
  const drive = getActiveDrive();
  if (!drive) return;
  document.getElementById('smartDriveName').textContent = `${drive.letter} ${drive.model}`;
  const badge = document.getElementById('smartOverallBadge');
  badge.textContent = `${drive.healthPct}% · ${drive.statusLabel}`;

  document.getElementById('smartTableBody').innerHTML = drive.smart.map((row) => {
    const statusText = {
      ok: '<span class="mono font-medium text-[var(--ok)]">OK</span>',
      warn: '<span class="mono font-medium text-[var(--warn)]">Atenção</span>',
      crit: '<span class="mono font-medium text-[var(--crit)]">Crítico</span>'
    }[row.status];

    return `
      <tr>
        <td class="mono py-2 pr-3 text-[var(--muted)]">${row.id}</td>
        <td class="py-2 pr-3 text-[var(--ink)]">${row.name}</td>
        <td class="mono py-2 pr-3 text-right text-[var(--ink)]">${row.raw}</td>
        <td class="py-2 text-right">${statusText}</td>
      </tr>
    `;
  }).join('');
}

function buildActiveAlerts() {
  const all = [];
  const totalCleanup = state.cleanupItems.filter((i) => !i.cleaned).reduce((a, b) => a + b.sizeGb, 0);
  if (totalCleanup > 0.1) {
    all.push({
      id: `cleanup-${totalCleanup.toFixed(0)}`,
      severity: 'warn',
      title: `${totalCleanup.toFixed(1)} GB recuperáveis`,
      desc: 'Caches e temporários prontos na aba Limpeza.',
      action: 'Ir para Limpeza',
      view: 'cleanup'
    });
  }
  const lowSpaceDrives = state.drives.filter((d) => d.usagePercent >= 85);
  lowSpaceDrives.forEach((d) => {
    all.push({
      id: `lowspace-${d.letter}`,
      severity: 'warn',
      title: `Disco ${d.letter} quase cheio (${d.usagePercent}%)`,
      desc: `Restam apenas ${d.freeGb} GB livres em ${d.model}.`,
      action: 'Ver Limpeza',
      view: 'cleanup'
    });
  });

  const bsods = state.logsReport.entries.filter((e) => e.category === 'bsod');
  if (bsods.length > 0) {
    all.push({
      id: `bsod-${bsods[0].id}`,
      severity: 'crit',
      title: `${bsods.length} Tela(s) Azul(is) nos logs`,
      desc: `Último: ${bsods[0].code} (${bsods[0].date}).`,
      action: 'Ver logs BSOD',
      view: 'logs'
    });
  }
  return all;
}

function renderDiagnostics() {
  const allAlerts = buildActiveAlerts();
  const visible = allAlerts.filter((a) => !state.dismissedAlerts.includes(a.id));

  document.getElementById('alertCountBadge').textContent = `${visible.length}`;
  const restoreBtn = document.getElementById('restoreAlertsBtn');
  const clearAllBtn = document.getElementById('clearAllAlertsBtn');

  if (state.dismissedAlerts.length > 0) restoreBtn.classList.remove('hidden');
  else restoreBtn.classList.add('hidden');

  clearAllBtn.style.display = visible.length > 0 ? 'inline' : 'none';

  const list = document.getElementById('diagnosticsList');
  list.innerHTML = visible.length
    ? visible.map((a) => `
      <div class="py-2.5">
        <div class="flex items-start justify-between gap-2">
          <p class="text-xs font-medium text-[var(--ink)]">${a.title}</p>
          <button type="button" data-dismiss-id="${a.id}" class="dismiss-alert-btn shrink-0 text-[11px] text-[var(--muted)] hover:text-[var(--ink)]" title="Marcar como visto">Visto ✓</button>
        </div>
        <p class="mt-0.5 text-xs text-[var(--muted)]">${a.desc}</p>
        <button type="button" data-go-view="${a.view}" class="go-view-btn mt-1.5 rounded-[4px] border border-[var(--line-strong)] bg-[var(--surface)] px-2 py-1 text-[11px] font-medium text-[var(--ink)] transition hover:bg-[var(--surface-alt)]">${a.action}</button>
      </div>
    `).join('')
    : '<p class="py-3 text-xs text-[var(--muted)]">Tudo limpo — nenhum alerta pendente.</p>';

  list.querySelectorAll('.go-view-btn').forEach((btn) => {
    btn.addEventListener('click', () => switchView(btn.dataset.goView));
  });
  list.querySelectorAll('.dismiss-alert-btn').forEach((btn) => {
    btn.addEventListener('click', () => {
      const id = btn.dataset.dismissId;
      if (!state.dismissedAlerts.includes(id)) {
        state.dismissedAlerts.push(id);
        saveDismissedAlerts(state.dismissedAlerts);
        renderDiagnostics();
        showToast('Alerta marcado como visto.');
      }
    });
  });
}

function renderCleanupView() {
  const remainingTotal = state.cleanupItems.filter((i) => !i.cleaned).reduce((acc, i) => acc + i.sizeGb, 0);
  document.getElementById('navCleanupBadge').textContent = `${remainingTotal.toFixed(1)} GB`;

  const selectedTotal = state.cleanupItems.filter((i) => i.checked && !i.cleaned).reduce((acc, i) => acc + i.sizeGb, 0);
  document.getElementById('cleanupSelectedTotal').textContent = `${selectedTotal.toFixed(1)} GB selecionados`;
  document.getElementById('executeCleanupBtn').disabled = selectedTotal === 0;

  const list = document.getElementById('cleanupChecklist');
  list.innerHTML = state.cleanupItems.map((item) => `
    <label class="flex cursor-pointer items-start justify-between gap-3 py-3 ${item.cleaned ? 'opacity-50' : ''}">
      <div class="flex items-start gap-2.5">
        <input type="checkbox" data-cleanup-id="${item.id}" ${item.checked ? 'checked' : ''} ${item.cleaned ? 'disabled' : ''} class="cleanup-checkbox mt-0.5 h-4 w-4 accent-[#ad4515]" />
        <div>
          <p class="text-xs font-medium text-[var(--ink)]">${item.name}</p>
          <p class="mono mt-0.5 text-[11px] text-[var(--muted)]">${item.path}</p>
          <p class="mt-0.5 text-xs text-[var(--muted)]">${item.desc}</p>
        </div>
      </div>
      <span class="mono shrink-0 text-xs font-semibold text-[var(--ink)]">${item.cleaned ? '0.0 GB' : item.sizeGb.toFixed(2) + ' GB'}</span>
    </label>
  `).join('');

  list.querySelectorAll('.cleanup-checkbox').forEach((cb) => {
    cb.addEventListener('change', () => {
      const item = state.cleanupItems.find((i) => i.id === cb.dataset.cleanupId);
      if (item) item.checked = cb.checked;
      renderCleanupView();
    });
  });

  const logEl = document.getElementById('cleanupLogList');
  logEl.innerHTML = state.cleanupLogs.map((l) => `<div>${l}</div>`).join('');
}

async function handleExecuteCleanup() {
  const selectedIds = state.cleanupItems.filter((i) => i.checked && !i.cleaned).map((i) => i.id);
  if (!selectedIds.length) return;

  setBusy(true, 'Limpando caches selecionados...');
  try {
    if (isTauri) {
      const res = await invoke('execute_cleanup', { targetIds: selectedIds });
      const now = new Date().toLocaleTimeString('pt-BR', { hour: '2-digit', minute: '2-digit', second: '2-digit' });
      res.logs.forEach((line) => state.cleanupLogs.unshift(`[${now}] ${line}`));
      showToast(`${res.totalFreedGb.toFixed(2)} GB limpos.`);
      await runFullScan();
    } else {
      state.cleanupItems.forEach((i) => {
        if (selectedIds.includes(i.id)) {
          i.cleaned = true;
          i.checked = false;
          state.cleanupLogs.unshift(`[Preview] REMOVIDO ${i.sizeGb.toFixed(2)} GB · ${i.name}`);
        }
      });
      renderAll();
    }
  } catch (err) {
    showToast(`Erro na limpeza: ${err}`);
  } finally {
    setBusy(false);
  }
}

function renderOptimizations() {
  document.querySelectorAll('.power-plan-btn').forEach((btn) => {
    const active = btn.dataset.powerPlan === state.activePowerPlan;
    btn.className = `power-plan-btn rounded-[3px] px-2.5 py-1 text-xs font-medium transition ${
      active ? 'bg-[var(--surface)] text-[var(--ink)] shadow-sm' : 'text-[var(--muted)] hover:text-[var(--ink)]'
    }`;
  });

  const list = document.getElementById('optimizationsList');
  list.innerHTML = state.optimizations.map((opt) => `
    <div class="flex items-start justify-between gap-4 py-3.5">
      <div class="min-w-0">
        <div class="flex flex-wrap items-center gap-2">
          <p class="text-xs font-semibold text-[var(--ink)]">${opt.name}</p>
          <span class="mono rounded-[3px] px-1.5 py-0.5 text-[10px] font-medium ${opt.enabled ? 'bg-[#146c43]/10 text-[var(--ok)]' : 'bg-[var(--surface-alt)] text-[var(--muted)]'}">${opt.enabled ? 'Aplicado no Windows' : 'Padrão do Windows'}</span>
        </div>
        <p class="mt-1 text-xs text-[var(--muted)]">${opt.desc}</p>
        <p class="mono mt-1 text-[11px] text-[var(--muted)]">Comando: ${opt.cmd}</p>
      </div>
      <button type="button" role="switch" aria-checked="${opt.enabled}" aria-label="${opt.name}" data-opt-id="${opt.id}" class="opt-switch switch-track mt-0.5">
        <span class="switch-thumb"></span>
      </button>
    </div>
  `).join('');

  list.querySelectorAll('.opt-switch').forEach((sw) => {
    sw.addEventListener('click', async () => {
      const opt = state.optimizations.find((o) => o.id === sw.dataset.optId);
      if (!opt) return;
      const next = !opt.enabled;

      if (isTauri) {
        setBusy(true, `Aplicando: ${opt.name}...`);
        try {
          const res = await invoke('toggle_optimization', { id: opt.id, enable: next });
          const refreshed = await invoke('get_optimizations_status');
          state.activePowerPlan = refreshed.activePowerPlan || state.activePowerPlan;
          state.optimizations = refreshed.items || state.optimizations;
          renderOptimizations();
          showToast(res.message);
        } catch (err) {
          showToast(String(err));
        } finally {
          setBusy(false);
        }
      } else {
        opt.enabled = next;
        renderOptimizations();
      }
    });
  });

  const saved = state.optimizations.filter((o) => o.enabled).reduce((a, b) => a + b.spaceGb, 0);
  document.getElementById('optSpaceSaved').textContent = `${saved.toFixed(1)} GB`;
}

function renderSystemLogs() {
  const bsodCount = state.logsReport.entries.filter((e) => e.category === 'bsod').length;
  document.getElementById('navBsodBadge').textContent = `${bsodCount} BSOD`;
  document.getElementById('minidumpSummaryText').textContent = `Minidumps encontrados em C:\\Windows\\Minidump: ${state.logsReport.minidumpCount}`;

  document.querySelectorAll('.log-filter-btn').forEach((btn) => {
    const active = btn.dataset.logFilter === state.logFilter;
    btn.className = `log-filter-btn rounded-[4px] border px-2.5 py-1 text-xs font-medium transition ${
      active ? 'border-[var(--ink)] bg-[var(--ink)] text-white' : 'border-[var(--line-strong)] bg-[var(--surface)] text-[var(--muted)]'
    }`;
  });

  const filtered = state.logFilter === 'all'
    ? state.logsReport.entries
    : state.logsReport.entries.filter((e) => e.category === state.logFilter);

  const list = document.getElementById('systemLogsList');
  list.innerHTML = filtered.length
    ? filtered.map((log) => `
      <article class="py-3.5">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex flex-wrap items-center gap-2">
            <span class="mono rounded-[3px] px-1.5 py-0.5 text-[11px] font-medium ${log.severity === 'crit' ? 'bg-[#b42318]/10 text-[var(--crit)]' : 'bg-[#8a5300]/10 text-[var(--warn)]'}">${log.code}</span>
            <h3 class="text-xs font-semibold text-[var(--ink)]">${log.title}</h3>
          </div>
          <span class="mono text-[11px] text-[var(--muted)]">${log.date}</span>
        </div>
        <p class="mono mt-1.5 text-[11px] text-[var(--ink)]">Origem provável: ${log.culprit}</p>
        <p class="mt-1 text-xs text-[var(--muted)]">${log.summary}</p>
        <p class="mt-1.5 rounded-[4px] border border-[var(--line)] bg-[#ffffff] px-2.5 py-1.5 text-xs text-[var(--ink)]"><strong>O que fazer:</strong> ${log.fix}</p>
      </article>
    `).join('')
    : '<p class="py-4 text-xs text-[var(--muted)]">Nenhum evento registrado para este filtro.</p>';
}

function switchView(viewName) {
  state.activeView = viewName;
  const compactStrip = document.getElementById('compactHardwareStrip');
  if (compactStrip) {
    if (viewName === 'home') compactStrip.classList.add('hidden');
    else compactStrip.classList.remove('hidden');
  }

  ['home', 'disks', 'cleanup', 'optimize', 'logs'].forEach((v) => {
    const el = document.getElementById(`view-${v}`);
    if (!el) return;
    if (v === viewName) {
      el.classList.remove('hidden');
      if (v === 'disks' || v === 'cleanup' || v === 'optimize') el.classList.add('grid');
    } else {
      el.classList.add('hidden');
      el.classList.remove('grid');
    }
  });

  document.querySelectorAll('.view-tab-btn').forEach((btn) => {
    const active = btn.dataset.view === viewName;
    btn.className = `view-tab-btn inline-flex min-h-[36px] items-center gap-1.5 rounded-[4px] px-3 text-xs font-medium transition ${
      active ? 'bg-[var(--ink)] text-white' : 'text-[var(--muted)] hover:bg-[var(--surface-alt)] hover:text-[var(--ink)]'
    }`;
  });
}

function setBusy(isBusy, title = 'Aplicando ajuste no Windows...') {
  const overlay = document.getElementById('actionBusyOverlay');
  const titleEl = document.getElementById('actionBusyTitle');
  if (!overlay) return;
  if (isBusy) {
    if (titleEl) titleEl.textContent = title;
    overlay.classList.remove('hidden');
    overlay.classList.add('flex');
  } else {
    overlay.classList.add('hidden');
    overlay.classList.remove('flex');
  }
}

function showToast(msg) {
  const toast = document.getElementById('toast');
  toast.textContent = msg;
  toast.classList.remove('opacity-0', 'translate-y-3');
  toast.classList.add('opacity-100', 'translate-y-0');
  clearTimeout(window.__toastTimer);
  window.__toastTimer = setTimeout(() => {
    toast.classList.add('opacity-0', 'translate-y-3');
    toast.classList.remove('opacity-100', 'translate-y-0');
  }, 2800);
}

function renderAll() {
  renderHeaderAndKpis();
  renderHomeDiskDonut();
  renderHomeServices();
  renderDriveTabs();
  renderLensButtons();
  renderStorageBar();
  renderGridAndLegend();
  renderSmartTable();
  renderDiagnostics();
  renderCleanupView();
  renderOptimizations();
  renderSystemLogs();
}

document.querySelectorAll('.view-tab-btn').forEach((btn) => {
  btn.addEventListener('click', () => switchView(btn.dataset.view));
});
document.querySelectorAll('.lens-btn').forEach((btn) => {
  btn.addEventListener('click', () => {
    state.lens = btn.dataset.lens;
    state.filterKey = null;
    state.selectedSlotIndex = null;
    renderAll();
  });
});
document.querySelectorAll('.log-filter-btn').forEach((btn) => {
  btn.addEventListener('click', () => {
    state.logFilter = btn.dataset.logFilter;
    renderSystemLogs();
  });
});
document.querySelectorAll('.power-plan-btn').forEach((btn) => {
  btn.addEventListener('click', async () => {
    const plan = btn.dataset.powerPlan;
    if (isTauri) {
      setBusy(true, 'Alterando plano de energia...');
      try {
        const msg = await invoke('set_power_plan', { plan });
        const refreshed = await invoke('get_optimizations_status');
        state.activePowerPlan = refreshed.activePowerPlan || plan;
        state.optimizations = refreshed.items || state.optimizations;
        renderOptimizations();
        showToast(msg);
      } catch (err) {
        showToast(String(err));
      } finally {
        setBusy(false);
      }
    } else {
      state.activePowerPlan = plan;
      renderOptimizations();
      showToast(`Plano alterado (Preview): ${plan}`);
    }
  });
});

document.getElementById('refreshServicesBtn').addEventListener('click', async () => {
  if (isTauri) {
    setBusy(true, 'Atualizando serviços...');
    try {
      state.services = await invoke('list_background_services');
      renderHomeServices();
      showToast('Lista de serviços atualizada.');
    } catch (err) {
      showToast(String(err));
    } finally {
      setBusy(false);
    }
  } else {
    renderHomeServices();
    showToast('Serviços atualizados (Preview).');
  }
});

document.getElementById('adminBtn').addEventListener('click', async () => {
  if (!isTauri) {
    showToast('Elevação UAC disponível apenas no app Windows compilado.');
    return;
  }
  try {
    await invoke('relaunch_as_admin');
  } catch (err) {
    showToast(String(err));
  }
});

document.getElementById('runScanBtn').addEventListener('click', runFullScan);
document.getElementById('rescanCleanupBtn').addEventListener('click', runFullScan);
document.getElementById('executeCleanupBtn').addEventListener('click', handleExecuteCleanup);
document.getElementById('selectAllCleanupBtn').addEventListener('click', () => {
  state.cleanupItems.forEach((i) => { if (!i.cleaned) i.checked = true; });
  renderCleanupView();
});
document.getElementById('clearCleanupLogBtn').addEventListener('click', () => {
  state.cleanupLogs = [];
  renderCleanupView();
});

document.getElementById('clearAllAlertsBtn').addEventListener('click', () => {
  const all = buildActiveAlerts().map((a) => a.id);
  state.dismissedAlerts = Array.from(new Set([...state.dismissedAlerts, ...all]));
  saveDismissedAlerts(state.dismissedAlerts);
  renderDiagnostics();
  showToast('Alertas marcados como vistos.');
});

document.getElementById('restoreAlertsBtn').addEventListener('click', () => {
  state.dismissedAlerts = [];
  saveDismissedAlerts([]);
  renderDiagnostics();
  showToast('Alertas restaurados.');
});

document.getElementById('copyAiReportBtn').addEventListener('click', () => {
  const report = buildAiPromptReport();
  if (!report) {
    showToast('Aguarde a verificação terminar antes de copiar.');
    return;
  }
  copyTextSafe(report, 'Relatório completo copiado! Cole direto na sua IA.');
});

document.getElementById('copyLogsAiBtn').addEventListener('click', () => {
  const report = buildLogsAiPrompt();
  copyTextSafe(report, 'Logs e BSODs copiados para enviar à IA!');
});

const specModal = document.getElementById('specModal');
document.getElementById('exportCardBtn').addEventListener('click', () => {
  if (!state.systemData) return;
  document.getElementById('modalHostname').textContent = state.systemData.system.hostname;
  document.getElementById('modalDriveCount').textContent = `${state.drives.length} disco(s)`;
  document.getElementById('modalSpecsList').innerHTML = `
    <div><dt class="text-[11px] text-[var(--muted)]">CPU</dt><dd class="font-medium text-[var(--ink)]">${state.systemData.cpu.brand}</dd></div>
    <div><dt class="text-[11px] text-[var(--muted)]">GPU</dt><dd class="font-medium text-[var(--ink)]">${state.extendedData.gpu.name}</dd></div>
    <div><dt class="text-[11px] text-[var(--muted)]">RAM</dt><dd class="font-medium text-[var(--ink)]">${state.systemData.memory.totalGb} GB</dd></div>
    <div><dt class="text-[11px] text-[var(--muted)]">SO</dt><dd class="font-medium text-[var(--ink)]">${state.systemData.system.osName}</dd></div>
  `;
  const drive = getActiveDrive();
  if (drive) {
    document.getElementById('modalDriveLabel').textContent = drive.letter;
    const sample = (state.driveSlots[drive.id] || []).slice(0, 156);
    document.getElementById('modalMiniGrid').innerHTML = sample.map((s) => {
      const meta = LENS_CONFIG.smart.levels.find((l) => l.key === s.smartKey);
      return `<div class="gh-mini-cell" style="background-color:${meta ? meta.color : '#ebedf0'}"></div>`;
    }).join('');
  }
  specModal.classList.remove('hidden');
  specModal.classList.add('flex');
});
document.getElementById('closeSpecModalBtn').addEventListener('click', () => {
  specModal.classList.add('hidden');
  specModal.classList.remove('flex');
});
document.getElementById('copyMarkdownBtn').addEventListener('click', () => {
  if (!state.systemData) return;
  const md = [
    `### ${state.systemData.system.hostname} — Kerno Snapshot`,
    `- **CPU:** ${state.systemData.cpu.brand}`,
    `- **GPU:** ${state.extendedData.gpu.name}`,
    `- **RAM:** ${state.systemData.memory.totalGb} GB`,
    ...state.drives.map((d) => `- **${d.letter}** ${d.model} — ${d.healthPct}% (${d.usedGb}/${d.totalGb} GB)`)
  ].join('\n');
  copyTextSafe(md, 'Resumo Markdown copiado.');
});

switchView('home');
runFullScan().then(() => {
  if (state.liveTimer) clearInterval(state.liveTimer);
  state.liveTimer = setInterval(pollLiveMetrics, 2000);
});
if (window.lucide) window.lucide.createIcons();
