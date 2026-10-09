import React from "react";
import { createRoot } from "react-dom/client";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import "./style.css";

type PaceAnalysis = {
  usageFraction: number | null;
  elapsedFraction: number | null;
  remainingDurationSeconds: number | null;
  paceDeltaPp: number | null;
  paceRatio: number | null;
  sustainableRemainingRatio: number | null;
  projectedTotalPercent: number | null;
  classification: string;
  unavailableReason: string | null;
  quality: string;
};

type StatusWindow = {
  key: { limitId: string; slot: string };
  limitName: string | null;
  usedPercent: number;
  durationMinutes: number | null;
  resetsAt: number | null;
  analysis: PaceAnalysis;
};

type StatusDocument = {
  schemaVersion: number;
  codexVersion: string;
  capturedAt: number;
  windows: StatusWindow[];
  events: { kind: string }[];
};

type HistoryPoint = {
  capturedAt: number;
  key: { limitId: string; slot: string };
  usedPercent: number;
  elapsedFraction: number | null;
  quality: string;
};

type AppSettings = {
  language: "zh-CN" | "en";
  refreshIntervalSeconds: number;
  launchAtLogin: boolean;
  startMinimized: boolean;
  historyRetentionDays: number;
  paceWarningThresholdPp: number;
  paceCriticalThresholdPp: number;
  notificationsEnabled: boolean;
  notifyWhenFast: boolean;
  notifyOnReset: boolean;
  notifyOnUnavailable: boolean;
};

const messages = {
  "zh-CN": {
    title: "用量节奏", refresh: "刷新", refreshing: "正在刷新…", retry: "重试",
    errorTitle: "无法更新配额", staleWarning: "刷新失败，当前显示的数据可能已过期。",
    connecting: "正在连接 Codex", readingQuota: "正在从本地 App Server 读取配额窗口。",
    liveStatus: "实时状态", quotaWindows: "个配额窗口", quotaWindow: "个配额窗口",
    compareTime: "对比配额使用量与窗口时间进度。", noWindows: "未返回配额窗口",
    noWindowsDetail: "App Server 已响应，但没有返回配额窗口。", updated: "更新时间",
    localOnly: "仅保存在本机", unavailable: "暂不可用", historyNeedTwo: "此窗口至少需要两条可靠的历史快照才能绘图。",
    historyActual: "历史记录 · 实际用量与均匀节奏", windowStart: "窗口开始", reset: "重置",
    usage: "已用配额", time: "时间进度", paceUnavailable: "节奏暂不可用", rateUnavailable: "速率暂不可用",
    sustainable: "剩余配额可持续速率", estimatedEnd: "预计窗口结束时用量",
    ahead: "用量快于均匀节奏。", below: "用量低于均匀节奏。", near: "用量接近均匀节奏。",
    estimateNote: "这是节奏估算，不代表对后续任务的预测。", resetIn: "距离重置",
    quality: "数据质量", paceUnavailableReason: "节奏暂不可用：",
    about: "关于 Codex Pace", settings: "设置", aboutDescription: "本地配额节奏监视器。Codex 身份验证由已安装的 Codex App Server 管理。",
    version: "版本 0.1.0 · Windows 桌面版", close: "关闭", cancel: "取消", save: "保存设置", saving: "正在保存…",
    loadingSettings: "正在加载设置…", language: "显示语言", simplifiedChinese: "简体中文", english: "English",
    refreshInterval: "刷新间隔", seconds30: "30 秒", minute1: "1 分钟", minutes2: "2 分钟", minutes5: "5 分钟", minutes10: "10 分钟",
    historyRetention: "历史记录保留时间", days30: "30 天", days90: "90 天", days180: "180 天", year1: "1 年",
    warningThreshold: "节奏提醒阈值（百分点）", criticalThreshold: "节奏严重阈值（百分点）",
    launchAtLogin: "登录时启动", startMinimized: "启动时最小化（下次生效）", enableNotifications: "启用通知",
    notifyFast: "节奏过快时通知", notifyReset: "配额窗口确认重置时通知", notifyUnavailable: "配额数据不可用时通知",
    slotPrimary: "主窗口", slotSecondary: "次窗口", slotOther: "其他窗口",
    spare: "余量充足", onTrack: "正常", aheadClass: "偏快", fast: "过快", classificationUnavailable: "不可用",
    reliable: "可靠", insufficient: "数据不足", missingDuration: "缺少窗口时长", missingReset: "缺少重置时间",
    anchorUncertain: "窗口起点不确定", resetDetected: "检测到重置", backendChanged: "后端已变化", stale: "数据已过期",
    reasonFutureStart: "窗口起点晚于当前时间", reasonMissingDuration: "缺少窗口时长", reasonMissingReset: "缺少重置时间",
    reasonInvalidUsage: "用量数据无效", reasonInvalidDuration: "窗口时长无效", reasonResetPassed: "重置时间已过",
    reasonInvalidTimestamp: "时间戳无效", reasonInvalidConfiguration: "计算设置无效",
    reasonAnchorUncertain: "窗口起点不确定", reasonStale: "数据已过期", reasonUnavailable: "所需数据不可用",
    languageInvalid: "所选语言无效。", authenticationError: "Codex 尚未登录，请先登录 Codex。",
    codexMissing: "未找到 Codex 命令，请检查安装和 PATH。", appServerError: "无法连接 Codex App Server。",
    timeoutError: "Codex App Server 响应超时。", storageError: "本地历史记录暂不可用，实时配额仍会显示。",
    genericError: "操作失败，请重试。", technicalDetails: "技术详情",
  },
  en: {
    title: "Usage rhythm", refresh: "Refresh", refreshing: "Refreshing…", retry: "Try again",
    errorTitle: "Could not update quota", staleWarning: "Refresh failed; the displayed quota data may be stale.",
    connecting: "Connecting to Codex", readingQuota: "Reading quota windows from the local App Server.",
    liveStatus: "LIVE STATUS", quotaWindows: "quota windows", quotaWindow: "quota window",
    compareTime: "Compare usage with elapsed window time.", noWindows: "No quota windows returned",
    noWindowsDetail: "The App Server responded without quota windows.", updated: "Updated",
    localOnly: "Local data only", unavailable: "Unavailable", historyNeedTwo: "History chart needs two reliable stored snapshots for this window.",
    historyActual: "History · actual usage vs even pace", windowStart: "Window start", reset: "Reset",
    usage: "Usage", time: "Time", paceUnavailable: "Pace unavailable", rateUnavailable: "Rate unavailable",
    sustainable: "Remaining sustainable rate", estimatedEnd: "Estimated end usage",
    ahead: "Usage is ahead of the even-use schedule.", below: "Usage is below the even-use schedule.", near: "Usage is near the even-use schedule.",
    estimateNote: "This is a pace estimate, not a forecast of future work.", resetIn: "Reset in",
    quality: "Quality", paceUnavailableReason: "Pace unavailable:",
    about: "About Codex Pace", settings: "Settings", aboutDescription: "A local-first quota pace monitor. Codex authentication remains managed by the installed Codex App Server.",
    version: "Version 0.1.0 · Windows desktop", close: "Close", cancel: "Cancel", save: "Save settings", saving: "Saving…",
    loadingSettings: "Loading settings…", language: "Display language", simplifiedChinese: "简体中文", english: "English",
    refreshInterval: "Refresh interval", seconds30: "30 seconds", minute1: "1 minute", minutes2: "2 minutes", minutes5: "5 minutes", minutes10: "10 minutes",
    historyRetention: "History retention", days30: "30 days", days90: "90 days", days180: "180 days", year1: "1 year",
    warningThreshold: "Pace warning threshold (pp)", criticalThreshold: "Pace critical threshold (pp)",
    launchAtLogin: "Launch at login", startMinimized: "Start minimized (next launch)", enableNotifications: "Enable notifications",
    notifyFast: "Notify when pace becomes FAST", notifyReset: "Notify on confirmed quota reset", notifyUnavailable: "Notify when quota data becomes unavailable",
    slotPrimary: "Primary", slotSecondary: "Secondary", slotOther: "Other",
    spare: "SPARE", onTrack: "ON TRACK", aheadClass: "AHEAD", fast: "FAST", classificationUnavailable: "UNAVAILABLE",
    reliable: "Reliable", insufficient: "Insufficient data", missingDuration: "Missing duration", missingReset: "Missing reset time",
    anchorUncertain: "Uncertain window start", resetDetected: "Reset detected", backendChanged: "Backend changed", stale: "Stale",
    reasonFutureStart: "window start is in the future", reasonMissingDuration: "missing duration", reasonMissingReset: "missing reset time",
    reasonInvalidUsage: "invalid usage", reasonInvalidDuration: "invalid window duration", reasonResetPassed: "reset time has passed",
    reasonInvalidTimestamp: "invalid timestamp", reasonInvalidConfiguration: "invalid calculation settings",
    reasonAnchorUncertain: "uncertain window start", reasonStale: "stale data", reasonUnavailable: "required data unavailable",
    languageInvalid: "The selected language is invalid.", authenticationError: "Codex is not signed in. Sign in to Codex first.",
    codexMissing: "Codex was not found. Check the installation and PATH.", appServerError: "Could not connect to the Codex App Server.",
    timeoutError: "The Codex App Server request timed out.", storageError: "Local history is unavailable; live quota will still be shown.",
    genericError: "The operation failed. Try again.", technicalDetails: "Technical details",
  },
} as const;

type Language = keyof typeof messages;
type MessageKey = keyof typeof messages["zh-CN"];

function t(language: Language, key: MessageKey): string {
  return messages[language][key];
}

function pct(value: number | null | undefined, language: Language) {
  return value == null ? t(language, "unavailable") : `${(value * 100).toFixed(0)}%`;
}

function duration(seconds: number | null, language: Language) {
  if (seconds == null) return t(language, "unavailable");
  const days = Math.floor(seconds / 86_400);
  const hours = Math.floor((seconds % 86_400) / 3_600);
  const minutes = Math.floor((seconds % 3_600) / 60);
  if (language === "zh-CN") {
    if (days) return `${days}天${hours}小时`;
    if (hours) return `${hours}小时${minutes}分钟`;
    return `${minutes}分钟`;
  }
  if (days) return `${days}d ${hours}h`;
  if (hours) return `${hours}h ${minutes}m`;
  return `${minutes}m`;
}

function slotLabel(slot: string, language: Language) {
  if (slot === "primary") return t(language, "slotPrimary");
  if (slot === "secondary") return t(language, "slotSecondary");
  return `${t(language, "slotOther")} · ${slot}`;
}

function classificationLabel(value: string, language: Language) {
  const labels: Record<string, MessageKey> = { SPARE: "spare", ON_TRACK: "onTrack", AHEAD: "aheadClass", FAST: "fast", UNAVAILABLE: "classificationUnavailable" };
  const key = labels[value];
  return key ? t(language, key) : value.replaceAll("_", " ");
}

function qualityLabel(value: string, language: Language) {
  const labels: Record<string, MessageKey> = { RELIABLE: "reliable", INSUFFICIENT_DATA: "insufficient", MISSING_DURATION: "missingDuration", MISSING_RESET_TIME: "missingReset", ANCHOR_UNCERTAIN: "anchorUncertain", RESET_DETECTED: "resetDetected", BACKEND_CHANGED: "backendChanged", STALE: "stale" };
  const key = labels[value];
  return key ? t(language, key) : value.replaceAll("_", " ");
}

function unavailableReason(value: string, language: Language) {
  const labels: Record<string, MessageKey> = { FUTURE_WINDOW_START: "reasonFutureStart", MISSING_DURATION: "reasonMissingDuration", MISSING_RESET_TIME: "reasonMissingReset", INVALID_USAGE: "reasonInvalidUsage", INVALID_DURATION: "reasonInvalidDuration", RESET_IN_PAST: "reasonResetPassed", INVALID_TIMESTAMP: "reasonInvalidTimestamp", INVALID_CONFIGURATION: "reasonInvalidConfiguration" };
  const key = labels[value.toUpperCase()];
  return key ? t(language, key) : t(language, "reasonUnavailable");
}

function friendlyError(error: string, language: Language) {
  const normalized = error.toLowerCase();
  if (normalized.includes("not authenticated") || normalized.includes("unauthenticated")) return t(language, "authenticationError");
  if (normalized.includes("executable was not found") || normalized.includes("codex executable was not found")) return t(language, "codexMissing");
  if (normalized.includes("timed out")) return t(language, "timeoutError");
  if (normalized.includes("sqlite") || normalized.includes("database")) return t(language, "storageError");
  if (normalized.includes("app server") || normalized.includes("stdio")) return t(language, "appServerError");
  return t(language, "genericError");
}

function HistoryChart({ window, points, language }: { window: StatusWindow; points: HistoryPoint[]; language: Language }) {
  const samples = points
    .filter((point) => point.key.limitId === window.key.limitId && point.key.slot === window.key.slot && point.elapsedFraction != null && (point.quality === "RELIABLE" || point.quality === "RESET_DETECTED"))
    .sort((left, right) => left.capturedAt - right.capturedAt);
  if (samples.length < 2) return <p className="hint">{t(language, "historyNeedTwo")}</p>;
  const coords = (point: HistoryPoint) => ({
    x: 8 + Math.max(0, Math.min(1, point.elapsedFraction ?? 0)) * 284,
    y: 8 + (100 - Math.max(0, Math.min(100, point.usedPercent))) * 0.84,
  });
  const actual = samples.map((point) => { const { x, y } = coords(point); return `${x},${y}`; }).join(" ");
  return <div className="history-chart"><p className="eyebrow">{t(language, "historyActual")}</p><svg viewBox="0 0 300 100" role="img" aria-label={`${t(language, "usage")} · ${window.key.limitId} ${slotLabel(window.key.slot, language)}`}>
    <line x1="8" y1="92" x2="292" y2="8" className="ideal-line" />
    <polyline points={actual} className="actual-line" />
    {samples.map((point) => { const { x, y } = coords(point); return <circle key={point.capturedAt} cx={x} cy={y} r="2.5" className="actual-point"/>; })}
  </svg><div className="chart-axis"><span>{t(language, "windowStart")}</span><span>{t(language, "reset")}</span></div></div>;
}

function WindowCard({ window, history, language }: { window: StatusWindow; history: HistoryPoint[]; language: Language }) {
  const analysis = window.analysis;
  const usedWidth = Math.max(0, Math.min(100, window.usedPercent));
  const elapsedWidth = analysis.elapsedFraction == null ? null : Math.max(0, Math.min(100, analysis.elapsedFraction * 100));
  const title = window.limitName || window.key.limitId;
  return (
    <article className="quota-card">
      <header className="card-heading">
        <div>
          <p className="eyebrow">{window.key.limitId} · {slotLabel(window.key.slot, language)}</p>
          <h2>{title}</h2>
        </div>
        <span className={`badge ${analysis.classification.toLowerCase()}`}>{classificationLabel(analysis.classification, language)}</span>
      </header>
      <div className="meter-row"><span>{t(language, "usage")}</span><div className="track"><div className="fill usage" style={{ width: `${usedWidth}%` }} /></div><strong>{window.usedPercent.toFixed(1)}%</strong></div>
      <div className="meter-row"><span>{t(language, "time")}</span><div className="track time-track">{elapsedWidth == null ? <i /> : <div className="fill elapsed" style={{ width: `${elapsedWidth}%` }} />}</div><strong>{pct(analysis.elapsedFraction, language)}</strong></div>
      <div className="pace-summary">
        <strong>{analysis.paceDeltaPp == null ? t(language, "paceUnavailable") : `${analysis.paceDeltaPp >= 0 ? "+" : ""}${analysis.paceDeltaPp.toFixed(1)}${language === "zh-CN" ? " 个百分点" : "pp"}`}</strong>
        <span>{analysis.paceRatio == null ? t(language, "rateUnavailable") : `${analysis.paceRatio.toFixed(2)}× ${language === "zh-CN" ? "节奏" : "pace"}`}</span>
      </div>
      <div className="planning-metrics">
        <span>{t(language, "sustainable")} <b>{analysis.sustainableRemainingRatio == null ? t(language, "unavailable") : `${analysis.sustainableRemainingRatio.toFixed(2)}×`}</b></span>
        <span>{t(language, "estimatedEnd")} <b>{analysis.projectedTotalPercent == null ? t(language, "unavailable") : `${analysis.projectedTotalPercent.toFixed(0)}%`}</b></span>
      </div>
      {analysis.classification !== "UNAVAILABLE" && <p className="planning-note">{analysis.classification === "FAST" || analysis.classification === "AHEAD" ? t(language, "ahead") : analysis.classification === "SPARE" ? t(language, "below") : t(language, "near")} {t(language, "estimateNote")}</p>}
      <footer className="card-footer">
        <span>{t(language, "resetIn")} <b>{duration(analysis.remainingDurationSeconds, language)}</b></span>
        <span>{t(language, "quality")} <b>{qualityLabel(analysis.quality, language)}</b></span>
      </footer>
      <HistoryChart window={window} points={history} language={language}/>
      {analysis.unavailableReason && <p className="hint">{t(language, "paceUnavailableReason")} {unavailableReason(analysis.unavailableReason, language)}</p>}
    </article>
  );
}

function App() {
  const [status, setStatus] = React.useState<StatusDocument | null>(null);
  const [error, setError] = React.useState<string | null>(null);
  const [busy, setBusy] = React.useState(false);
  const [history, setHistory] = React.useState<HistoryPoint[]>([]);
  const [panel, setPanel] = React.useState<"settings" | "about" | null>(null);
  const [settings, setSettings] = React.useState<AppSettings | null>(null);
  const [settingsError, setSettingsError] = React.useState<string | null>(null);
  const [settingsSaving, setSettingsSaving] = React.useState(false);
  const language: Language = settings?.language ?? "zh-CN";

  const openSettings = React.useCallback(async () => {
    setPanel("settings");
    setSettingsError(null);
    try {
      setSettings(await invoke<AppSettings>("get_settings"));
    } catch (cause) {
      setSettingsError(String(cause));
    }
  }, []);

  const saveSettings = React.useCallback(async () => {
    if (!settings) return;
    setSettingsSaving(true);
    setSettingsError(null);
    try {
      setSettings(await invoke<AppSettings>("update_settings", { settings }));
    } catch (cause) {
      setSettingsError(String(cause));
    } finally {
      setSettingsSaving(false);
    }
  }, [settings]);

  const refresh = React.useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      const result = await invoke<StatusDocument>("refresh_now");
      setStatus(result);
      setHistory(await invoke<HistoryPoint[]>("get_history_series", { limit: 240 }));
    } catch (cause) {
      setError(String(cause));
    } finally {
      setBusy(false);
    }
  }, []);

  const closePanel = React.useCallback(() => {
    if (panel === "settings") {
      void invoke<AppSettings>("get_settings").then(setSettings).catch(() => {});
    }
    setPanel(null);
  }, [panel]);

  React.useEffect(() => {
    document.documentElement.lang = language;
  }, [language]);

  React.useEffect(() => {
    void refresh();
    void invoke<AppSettings>("get_settings").then(setSettings).catch(() => {});
    let unlisten: (() => void) | undefined;
    let unlistenRefreshFailed: (() => void) | undefined;
    let unlistenAbout: (() => void) | undefined;
    let unlistenSettings: (() => void) | undefined;
    void listen<StatusDocument>("status-updated", (event) => { setStatus(event.payload); setError(null); void invoke<HistoryPoint[]>("get_history_series", { limit: 240 }).then(setHistory).catch(() => {}); }).then((stop) => { unlisten = stop; });
    void listen("refresh-failed", () => { setError("refresh-failed"); }).then((stop) => { unlistenRefreshFailed = stop; });
    void listen("show-about", () => setPanel("about")).then((stop) => { unlistenAbout = stop; });
    void listen("show-settings", () => { void openSettings(); }).then((stop) => { unlistenSettings = stop; });
    return () => { unlisten?.(); unlistenRefreshFailed?.(); unlistenAbout?.(); unlistenSettings?.(); };
  }, [openSettings, refresh]);

  return (
    <main className="shell">
      <header className="topbar">
        <div className="brand"><span className="brand-mark">P</span><div><p className="eyebrow">CODEX PACE</p><h1>{t(language, "title")}</h1></div></div>
        <button className="refresh-button" onClick={() => void refresh()} disabled={busy}>
          <span className={busy ? "spin" : ""}>↻</span>{busy ? t(language, "refreshing") : t(language, "refresh")}
        </button>
      </header>
      {error && <section className="error-banner"><strong>{t(language, "errorTitle")}</strong><span>{error === "refresh-failed" ? t(language, "staleWarning") : friendlyError(error, language)}</span><button onClick={() => void refresh()}>{t(language, "retry")}</button>{error !== "refresh-failed" && <details><summary>{t(language, "technicalDetails")}</summary><code>{error}</code></details>}</section>}
      {!status && !error && <section className="empty-state"><div className="loader"/><h2>{t(language, "connecting")}</h2><p>{t(language, "readingQuota")}</p></section>}
      {status && <>
        <section className="overview"><div><p className="eyebrow">{t(language, "liveStatus")} · {status.codexVersion}</p><h2>{status.windows.length} {status.windows.length === 1 ? t(language, "quotaWindow") : t(language, "quotaWindows")}</h2></div><p>{t(language, "compareTime")}</p></section>
        {status.windows.length ? <section className="cards">{status.windows.map((window) => <WindowCard key={`${window.key.limitId}/${window.key.slot}`} window={window} history={history} language={language}/>)}</section> : <section className="empty-state"><h2>{t(language, "noWindows")}</h2><p>{t(language, "noWindowsDetail")}</p></section>}
        <footer className="page-footer">{t(language, "updated")} {new Date(status.capturedAt * 1000).toLocaleTimeString(language)} <span>·</span> {t(language, "localOnly")}</footer>
      </>}
      {panel && <div className="modal-backdrop" role="presentation" onClick={closePanel}><section className="modal" role="dialog" aria-modal="true" aria-labelledby="modal-title" onClick={(event) => event.stopPropagation()}>
        <button className="modal-close" aria-label={t(language, "close")} onClick={closePanel}>×</button>
        <p className="eyebrow">CODEX PACE</p>
        <h2 id="modal-title">{panel === "about" ? t(language, "about") : t(language, "settings")}</h2>
        {panel === "about" ? <><p>{t(language, "aboutDescription")}</p><p>{t(language, "version")}</p><button className="refresh-button" onClick={closePanel}>{t(language, "close")}</button></> : settings ? <div className="settings-form">
          <label>{t(language, "language")}<select value={settings.language} onChange={(event) => setSettings({ ...settings, language: event.target.value as Language })}><option value="zh-CN">{t(language, "simplifiedChinese")}</option><option value="en">{t(language, "english")}</option></select></label>
          <label>{t(language, "refreshInterval")}<select value={settings.refreshIntervalSeconds} onChange={(event) => setSettings({ ...settings, refreshIntervalSeconds: Number(event.target.value) })}><option value={30}>{t(language, "seconds30")}</option><option value={60}>{t(language, "minute1")}</option><option value={120}>{t(language, "minutes2")}</option><option value={300}>{t(language, "minutes5")}</option><option value={600}>{t(language, "minutes10")}</option></select></label>
          <label>{t(language, "historyRetention")}<select value={settings.historyRetentionDays} onChange={(event) => setSettings({ ...settings, historyRetentionDays: Number(event.target.value) })}><option value={30}>{t(language, "days30")}</option><option value={90}>{t(language, "days90")}</option><option value={180}>{t(language, "days180")}</option><option value={365}>{t(language, "year1")}</option></select></label>
          <label>{t(language, "warningThreshold")}<input type="number" min="-9" max={settings.paceCriticalThresholdPp - 1} value={settings.paceWarningThresholdPp} onChange={(event) => setSettings({ ...settings, paceWarningThresholdPp: Number(event.target.value) })}/></label>
          <label>{t(language, "criticalThreshold")}<input type="number" min={settings.paceWarningThresholdPp + 1} max="100" value={settings.paceCriticalThresholdPp} onChange={(event) => setSettings({ ...settings, paceCriticalThresholdPp: Number(event.target.value) })}/></label>
          <div className="toggle-list">
            <label><input type="checkbox" checked={settings.launchAtLogin} onChange={(event) => setSettings({ ...settings, launchAtLogin: event.target.checked })}/> {t(language, "launchAtLogin")}</label>
            <label><input type="checkbox" checked={settings.startMinimized} onChange={(event) => setSettings({ ...settings, startMinimized: event.target.checked })}/> {t(language, "startMinimized")}</label>
            <label><input type="checkbox" checked={settings.notificationsEnabled} onChange={(event) => setSettings({ ...settings, notificationsEnabled: event.target.checked })}/> {t(language, "enableNotifications")}</label>
            <label><input type="checkbox" checked={settings.notifyWhenFast} onChange={(event) => setSettings({ ...settings, notifyWhenFast: event.target.checked })}/> {t(language, "notifyFast")}</label>
            <label><input type="checkbox" checked={settings.notifyOnReset} onChange={(event) => setSettings({ ...settings, notifyOnReset: event.target.checked })}/> {t(language, "notifyReset")}</label>
            <label><input type="checkbox" checked={settings.notifyOnUnavailable} onChange={(event) => setSettings({ ...settings, notifyOnUnavailable: event.target.checked })}/> {t(language, "notifyUnavailable")}</label>
          </div>
          {settingsError && <p className="hint">{friendlyError(settingsError, language)}</p>}
          <div className="settings-actions"><button className="refresh-button" onClick={closePanel}>{t(language, "cancel")}</button><button className="refresh-button primary" disabled={settingsSaving} onClick={() => void saveSettings()}>{settingsSaving ? t(language, "saving") : t(language, "save")}</button></div>
        </div> : <p>{settingsError ? friendlyError(settingsError, language) : t(language, "loadingSettings")}</p>}
      </section></div>}
    </main>
  );
}

createRoot(document.getElementById("root")!).render(<React.StrictMode><App /></React.StrictMode>);
