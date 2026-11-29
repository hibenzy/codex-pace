import React from "react";
import { createRoot } from "react-dom/client";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";
import { resetCreditExpiry, resetCreditsView } from "./ResetCredits.ts";
import type { ResetCreditsNotice, ResetCreditsSummary } from "./ResetCredits.ts";
import { activeProjectsForTasks } from "./pet/ActiveProject.ts";
import type { ActiveProject, CodexTaskActivity } from "./pet/ActiveProject.ts";
import { petStateForSnapshot } from "./pet/PetPresenter.ts";
import { subscribePresentation } from "./pet/PresentationClient.ts";
import { isValidPetAssetManifest, petClipForActivity } from "./pet/PetAssets.ts";
import { taskActivitiesForDisplay, taskActivityAt } from "./pet/TaskAnimation.ts";
import {
  PET_SPRITE_CELL_HEIGHT,
  PET_SPRITE_CELL_WIDTH,
  PET_WINDOW_INITIAL_HEIGHT,
  PET_WINDOW_WIDTH,
  petWindowHeight,
} from "./pet/PetWindowLayout.ts";
import { quotaProgressReadout } from "./pet/QuotaReadouts.ts";
import type { PresentationResult } from "./pet/contracts.ts";
import pacePetAtlas from "./pet/assets/pace-cat-v2.png";
import pacePetStill from "./pet/assets/pace-cat-still.png";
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
  rateLimitResetCredits?: ResetCreditsSummary | null;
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
  animationEnabled: boolean;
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
    resetCreditsTitle: "使用限额重置", resetCreditsDescription: "使用一次重置，即可恢复你的 5 小时限额、每周限额，或同时恢复两者。",
    availableResetCount: "可用重置次数", resetCreditsNotReported: "Codex App Server 未返回重置次数信息。",
    resetCreditCountUnavailable: "App Server 未提供可用次数。", resetCreditsNone: "当前没有可用重置次数。",
    resetCreditsDetailsUnavailable: "App Server 未返回每次重置的到期详情。",
    resetCreditsDetailsPartial: "已返回部分到期详情；详情列表可能受接口限制，可用次数以接口返回值为准。",
    resetCreditsInconsistent: "可用次数与详情列表不一致，请以可用次数为准。",
    resetCreditCodexType: "使用限额重置", resetCreditOtherType: "其他重置",
    resetCreditAvailable: "可用", resetCreditRedeeming: "正在重置", resetCreditRedeemed: "已使用", resetCreditStatusUnknown: "状态未知",
    resetCreditGrantedAt: "获得时间", resetCreditExpiresAt: "到期时间", resetCreditNeverExpires: "永不过期", resetCreditExpiryUnknown: "未提供到期时间",
    historyActual: "历史记录 · 实际用量与均匀节奏", windowStart: "窗口开始", reset: "重置",
    usage: "已用配额", time: "时间进度", paceUnavailable: "节奏暂不可用", rateUnavailable: "速率暂不可用",
    sustainable: "剩余配额可持续速率", estimatedEnd: "预计窗口结束时用量",
    ahead: "用量快于均匀节奏。", below: "用量低于均匀节奏。", near: "用量接近均匀节奏。",
    estimateNote: "这是节奏估算，不代表对后续任务的预测。", resetIn: "距离重置",
    quality: "数据质量", paceUnavailableReason: "节奏暂不可用：",
    about: "关于 Codex Pace", settings: "设置", aboutDescription: "本地配额节奏监视器。Codex 身份验证由已安装的 Codex App Server 管理。",
    version: "版本 0.1.25 · Windows 桌面版", close: "关闭", cancel: "取消", save: "保存设置", saving: "正在保存…",
    loadingSettings: "正在加载设置…", language: "显示语言", simplifiedChinese: "简体中文", english: "English",
    refreshInterval: "刷新间隔", seconds30: "30 秒", minute1: "1 分钟", minutes2: "2 分钟", minutes5: "5 分钟", minutes10: "10 分钟",
    historyRetention: "历史记录保留时间", days30: "30 天", days90: "90 天", days180: "180 天", year1: "1 年",
    warningThreshold: "节奏提醒阈值（百分点）", criticalThreshold: "节奏严重阈值（百分点）",
    launchAtLogin: "登录时启动", startMinimized: "启动时最小化（下次生效）", enableNotifications: "启用通知",
    notifyFast: "节奏过快时通知", notifyReset: "配额窗口确认重置时通知", notifyUnavailable: "配额数据不可用时通知",
    animationEnabled: "启用宠物动画（覆盖 Windows 减少动态效果设置）",
    taskBridgeTitle: "宠物任务显示", taskBridgeDescription: "可选安装 Codex 本地 hooks。会话标题读取自 Codex 本地状态库；若钩子内容为空，看板会通过桌面版 App Server 补取最新提问和回复，仅在内存缓存并脱敏显示。钩子只在本机保存提问、回复的脱敏短摘录、项目名和状态；不保存完整提示词或工作目录。安装后请在 Codex 中运行 /hooks 并审核信任。",
    taskBridgeInstall: "启用任务显示", taskBridgeInstalled: "任务显示已安装；请在 Codex 中运行 /hooks 审核并信任，然后重新开始一个任务。", taskBridgeError: "无法启用任务显示。",
    taskRunning: "正在处理", taskNeedsInput: "等待你确认", taskReady: "已完成", taskInterrupted: "已中断", taskWaiting: "等待 Codex 任务",
    activeProject: "当前活跃项目与会话", activeSessions: "个活跃会话", noActiveProject: "当前没有正在进行的会话", unnamedProject: "未识别项目",
    taskDisplayNotInstalled: "任务状态显示尚未启用", enableTaskDisplay: "前往设置启用", working: "正在执行", waitingInput: "等待确认",
    sessionName: "会话名", sessionTitleSyncing: "正在同步 Codex 会话标题", latestPrompt: "我的最新提问", promptPending: "等待下一条提问", latestResponse: "Codex 最新回复", responsePending: "等待本轮回复",
    lastActivity: "最近活动",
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
    resetCreditsTitle: "Usage limit reset", resetCreditsDescription: "Use one reset to restore your 5-hour limit, weekly limit, or both.",
    availableResetCount: "available resets", resetCreditsNotReported: "The Codex App Server did not return reset-credit information.",
    resetCreditCountUnavailable: "The App Server did not provide the available count.", resetCreditsNone: "No usage-limit resets are currently available.",
    resetCreditsDetailsUnavailable: "The App Server did not return per-reset expiry details.",
    resetCreditsDetailsPartial: "Some expiry details are shown; the App Server may cap the detail list. The available count remains authoritative.",
    resetCreditsInconsistent: "The available count and detail list differ; use the available count as authoritative.",
    resetCreditCodexType: "Usage limit reset", resetCreditOtherType: "Other reset",
    resetCreditAvailable: "Available", resetCreditRedeeming: "Redeeming", resetCreditRedeemed: "Redeemed", resetCreditStatusUnknown: "Status unknown",
    resetCreditGrantedAt: "Granted", resetCreditExpiresAt: "Expires", resetCreditNeverExpires: "Never expires", resetCreditExpiryUnknown: "Expiry not provided",
    historyActual: "History · actual usage vs even pace", windowStart: "Window start", reset: "Reset",
    usage: "Usage", time: "Time", paceUnavailable: "Pace unavailable", rateUnavailable: "Rate unavailable",
    sustainable: "Remaining sustainable rate", estimatedEnd: "Estimated end usage",
    ahead: "Usage is ahead of the even-use schedule.", below: "Usage is below the even-use schedule.", near: "Usage is near the even-use schedule.",
    estimateNote: "This is a pace estimate, not a forecast of future work.", resetIn: "Reset in",
    quality: "Quality", paceUnavailableReason: "Pace unavailable:",
    about: "About Codex Pace", settings: "Settings", aboutDescription: "A local-first quota pace monitor. Codex authentication remains managed by the installed Codex App Server.",
    version: "Version 0.1.25 · Windows desktop", close: "Close", cancel: "Cancel", save: "Save settings", saving: "Saving…",
    loadingSettings: "Loading settings…", language: "Display language", simplifiedChinese: "简体中文", english: "English",
    refreshInterval: "Refresh interval", seconds30: "30 seconds", minute1: "1 minute", minutes2: "2 minutes", minutes5: "5 minutes", minutes10: "10 minutes",
    historyRetention: "History retention", days30: "30 days", days90: "90 days", days180: "180 days", year1: "1 year",
    warningThreshold: "Pace warning threshold (pp)", criticalThreshold: "Pace critical threshold (pp)",
    launchAtLogin: "Launch at login", startMinimized: "Start minimized (next launch)", enableNotifications: "Enable notifications",
    notifyFast: "Notify when pace becomes FAST", notifyReset: "Notify on confirmed quota reset", notifyUnavailable: "Notify when quota data becomes unavailable",
    animationEnabled: "Enable pet animation (overrides Windows reduced-motion setting)",
    taskBridgeTitle: "Pet task display", taskBridgeDescription: "Optionally install local Codex hooks. Session titles come from Codex's local state database; if hook content is blank, the dashboard reads the latest question and reply through the Desktop App Server and keeps only redacted excerpts in memory. Hooks store redacted short excerpts, project name, and status locally. Full prompts and working directories are not saved. Review and trust the hooks in Codex with /hooks after installation.",
    taskBridgeInstall: "Enable task display", taskBridgeInstalled: "Task display is installed. Review and trust it with /hooks in Codex, then start a new task.", taskBridgeError: "Could not enable task display.",
    taskRunning: "Working", taskNeedsInput: "Needs your input", taskReady: "Ready", taskInterrupted: "Interrupted", taskWaiting: "Waiting for a Codex task",
    activeProject: "ACTIVE PROJECTS AND SESSIONS", activeSessions: "active sessions", noActiveProject: "No sessions are currently active", unnamedProject: "Unknown project",
    taskDisplayNotInstalled: "Task activity display is not enabled", enableTaskDisplay: "Enable it in Settings", working: "Working", waitingInput: "Waiting for input",
    sessionName: "Session", sessionTitleSyncing: "Syncing Codex session title", latestPrompt: "My latest prompt", promptPending: "Waiting for the next prompt", latestResponse: "Latest Codex reply", responsePending: "Waiting for this turn's reply",
    lastActivity: "Last activity",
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

function resetCreditsNoticeKey(notice: ResetCreditsNotice): MessageKey {
  const labels: Record<ResetCreditsNotice, MessageKey> = {
    "not-reported": "resetCreditsNotReported",
    "count-unavailable": "resetCreditCountUnavailable",
    none: "resetCreditsNone",
    "details-unavailable": "resetCreditsDetailsUnavailable",
    "details-partial": "resetCreditsDetailsPartial",
    "details-complete": "resetCreditsDetailsUnavailable",
    "details-inconsistent": "resetCreditsInconsistent",
  };
  return labels[notice];
}

function resetCreditStatusLabel(status: string | null, language: Language) {
  const labels: Record<string, MessageKey> = {
    available: "resetCreditAvailable",
    redeeming: "resetCreditRedeeming",
    redeemed: "resetCreditRedeemed",
  };
  const key = labels[status ?? ""];
  return key ? t(language, key) : t(language, "resetCreditStatusUnknown");
}

function resetCreditTimestamp(timestamp: number, language: Language) {
  const date = new Date(timestamp * 1_000);
  if (!Number.isFinite(date.getTime())) return t(language, "unavailable");
  return date.toLocaleString(language === "zh-CN" ? "zh-CN" : "en-US", { dateStyle: "medium", timeStyle: "short" });
}

function ResetCreditsPanel({ summary, language }: { summary: ResetCreditsSummary | null | undefined; language: Language }) {
  const view = resetCreditsView(summary);
  return <section className="reset-credits-panel">
    <header className="reset-credits-heading">
      <div><p className="eyebrow">{t(language, "resetCreditsTitle")}</p><p>{t(language, "resetCreditsDescription")}</p></div>
      <div className="reset-credits-count"><strong>{view.availableCount ?? t(language, "unavailable")}</strong><span>{t(language, "availableResetCount")}</span></div>
    </header>
    {view.notice !== "details-complete" && <p className="reset-credits-note">{t(language, resetCreditsNoticeKey(view.notice))}</p>}
    {view.credits && view.credits.length > 0 && <ul className="reset-credit-list">{view.credits.map((credit, index) => {
      const expiry = resetCreditExpiry(credit.expiresAt);
      const expiryText = expiry.kind === "at" ? resetCreditTimestamp(expiry.unixSeconds, language)
        : expiry.kind === "never" ? t(language, "resetCreditNeverExpires") : t(language, "resetCreditExpiryUnknown");
      return <li className="reset-credit-item" key={`${credit.resetType ?? "unknown"}-${credit.grantedAt ?? "unknown"}-${index}`}>
        <div className="reset-credit-item-heading">
          <strong>{credit.resetType == null ? t(language, "resetCreditOtherType") : credit.resetType === "codexRateLimits" ? t(language, "resetCreditCodexType") : t(language, "resetCreditOtherType")}</strong>
          <span className={`reset-credit-status ${credit.status === "available" ? "available" : ""}`}>{resetCreditStatusLabel(credit.status, language)}</span>
        </div>
        <div className="reset-credit-dates">
          {credit.grantedAt != null && <span>{t(language, "resetCreditGrantedAt")} · {resetCreditTimestamp(credit.grantedAt, language)}</span>}
          <span>{t(language, "resetCreditExpiresAt")} · {expiryText}</span>
        </div>
      </li>;
    })}</ul>}
  </section>;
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

function ActiveProjectPanel({
  projects,
  bridgeInstalled,
  language,
  onOpenSettings,
}: {
  projects: ActiveProject[];
  bridgeInstalled: boolean;
  language: Language;
  onOpenSettings: () => void;
}) {
  const statusLabel = (status: string) => status === "running" ? t(language, "working") : t(language, "waitingInput");
  const activeCount = projects.reduce((count, project) => count + project.sessions.length, 0);
  return <section className="activity-panel">
    <header className="activity-heading">
      <div>
        <p className="eyebrow">{t(language, "activeProject")}</p>
        <h2>{activeCount ? `${projects.length} ${language === "zh-CN" ? "个项目" : "projects"}` : bridgeInstalled ? t(language, "noActiveProject") : t(language, "taskDisplayNotInstalled")}</h2>
      </div>
      {activeCount > 0 && <span className="activity-count">{activeCount} {t(language, "activeSessions")}</span>}
    </header>
    {activeCount > 0 ? <div className="active-project-list">{projects.map((project) => <section className="active-project-group" key={project.projectName || "unknown-project"}>
      <h3>{project.projectName || t(language, "unnamedProject")}</h3>
      <div className="active-session-list">{project.sessions.map((session, index) => <article className="active-session" key={`${project.projectName}-${session.updatedAt}-${index}`}>
        <div className="active-session-heading">
          <div className="active-session-name"><span>{t(language, "sessionName")}</span><strong>{session.sessionName.trim() || t(language, "sessionTitleSyncing")}</strong></div>
          <span className={`active-session-status ${session.status}`}>{statusLabel(session.status)}</span>
        </div>
        <div className="active-session-reply"><span>{t(language, "latestPrompt")}</span><p>{session.latestPrompt.trim() || t(language, "promptPending")}</p></div>
        <div className="active-session-reply"><span>{t(language, "latestResponse")}</span><p>{session.latestResponse.trim() || t(language, "responsePending")}</p></div>
        <p>{t(language, "lastActivity")} · {new Date(session.updatedAt * 1000).toLocaleTimeString(language)}</p>
      </article>)}</div>
    </section>)}</div> : !bridgeInstalled && <button className="activity-enable" onClick={onOpenSettings}>{t(language, "enableTaskDisplay")}</button>}
  </section>;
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
  const [taskBridgeInstalled, setTaskBridgeInstalled] = React.useState(false);
  const [taskBridgeBusy, setTaskBridgeBusy] = React.useState(false);
  const [taskActivities, setTaskActivities] = React.useState<CodexTaskActivity[]>([]);
  const language: Language = settings?.language ?? "zh-CN";
  const activeProjects = activeProjectsForTasks(taskActivities);

  const openSettings = React.useCallback(async () => {
    setPanel("settings");
    setSettingsError(null);
    try {
      setSettings(await invoke<AppSettings>("get_settings"));
      setTaskBridgeInstalled(await invoke<boolean>("is_codex_task_bridge_installed"));
    } catch (cause) {
      setSettingsError(String(cause));
    }
  }, []);

  const installTaskBridge = React.useCallback(async () => {
    setTaskBridgeBusy(true);
    setSettingsError(null);
    try {
      await invoke("install_codex_task_bridge");
      setTaskBridgeInstalled(true);
    } catch (cause) {
      setSettingsError(String(cause));
    } finally {
      setTaskBridgeBusy(false);
    }
  }, []);

  const saveSettings = React.useCallback(async () => {
    if (!settings) return;
    setSettingsSaving(true);
    setSettingsError(null);
    try {
      setSettings(await invoke<AppSettings>("update_settings", { settings }));
      setPanel(null);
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
    void invoke<boolean>("is_codex_task_bridge_installed").then(setTaskBridgeInstalled).catch(() => {});
  }, []);

  React.useEffect(() => {
    if (!taskBridgeInstalled) {
      setTaskActivities([]);
      return;
    }
    let active = true;
    const readActivity = () => void invoke<CodexTaskActivity[]>("get_codex_task_activity")
      .then((activities) => { if (active) setTaskActivities(activities); })
      .catch(() => {});
    readActivity();
    const timer = globalThis.window.setInterval(readActivity, 1_500);
    return () => { active = false; globalThis.window.clearInterval(timer); };
  }, [taskBridgeInstalled]);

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
        <ResetCreditsPanel summary={status.rateLimitResetCredits} language={language}/>
      </>}
      <ActiveProjectPanel projects={activeProjects} bridgeInstalled={taskBridgeInstalled} language={language} onOpenSettings={() => void openSettings()}/>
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
          <div className="task-bridge-settings"><strong>{t(language, "taskBridgeTitle")}</strong><p>{t(language, "taskBridgeDescription")}</p>{taskBridgeInstalled ? <p className="hint">{t(language, "taskBridgeInstalled")}</p> : <button className="refresh-button" disabled={taskBridgeBusy} onClick={() => void installTaskBridge()}>{taskBridgeBusy ? t(language, "saving") : t(language, "taskBridgeInstall")}</button>}</div>
          <div className="toggle-list">
            <label><input type="checkbox" checked={settings.launchAtLogin} onChange={(event) => setSettings({ ...settings, launchAtLogin: event.target.checked })}/> {t(language, "launchAtLogin")}</label>
            <label><input type="checkbox" checked={settings.startMinimized} onChange={(event) => setSettings({ ...settings, startMinimized: event.target.checked })}/> {t(language, "startMinimized")}</label>
            <label><input type="checkbox" checked={settings.notificationsEnabled} onChange={(event) => setSettings({ ...settings, notificationsEnabled: event.target.checked })}/> {t(language, "enableNotifications")}</label>
            <label><input type="checkbox" checked={settings.notifyWhenFast} onChange={(event) => setSettings({ ...settings, notifyWhenFast: event.target.checked })}/> {t(language, "notifyFast")}</label>
            <label><input type="checkbox" checked={settings.notifyOnReset} onChange={(event) => setSettings({ ...settings, notifyOnReset: event.target.checked })}/> {t(language, "notifyReset")}</label>
            <label><input type="checkbox" checked={settings.notifyOnUnavailable} onChange={(event) => setSettings({ ...settings, notifyOnUnavailable: event.target.checked })}/> {t(language, "notifyUnavailable")}</label>
            <label><input type="checkbox" checked={settings.animationEnabled} onChange={(event) => setSettings({ ...settings, animationEnabled: event.target.checked })}/> {t(language, "animationEnabled")}</label>
          </div>
          {settingsError && <p className="hint">{friendlyError(settingsError, language)}</p>}
          <div className="settings-actions"><button className="refresh-button" onClick={closePanel}>{t(language, "cancel")}</button><button className="refresh-button primary" disabled={settingsSaving} onClick={() => void saveSettings()}>{settingsSaving ? t(language, "saving") : t(language, "save")}</button></div>
        </div> : <p>{settingsError ? friendlyError(settingsError, language) : t(language, "loadingSettings")}</p>}
      </section></div>}
    </main>
  );
}

function PetWindow() {
  const petRootRef = React.useRef<HTMLElement | null>(null);
  const [result, setResult] = React.useState<PresentationResult | null>(null);
  const [taskActivities, setTaskActivities] = React.useState<CodexTaskActivity[]>([]);
  const [taskRotationIndex, setTaskRotationIndex] = React.useState(0);
  const visibleTaskActivities = taskActivitiesForDisplay(taskActivities);
  const [language, setLanguage] = React.useState<Language>("zh-CN");
  const [animationEnabled, setAnimationEnabled] = React.useState(true);
  const [animationPhase, setAnimationPhase] = React.useState(0);
  const [visibleState, setVisibleState] = React.useState<PetState>("UNKNOWN");
  const [documentVisible, setDocumentVisible] = React.useState(!document.hidden);
  const [atlasReady, setAtlasReady] = React.useState(false);
  const latestSnapshot = React.useRef<PresentationResult["snapshot"]>(null);
  const celebrationTimer = React.useRef<ReturnType<typeof setTimeout> | null>(null);

  React.useEffect(() => {
    const root = petRootRef.current;
    if (!root) return;
    const info = root.querySelector(".pet-info");
    const petWindow = getCurrentWindow();
    let frame = 0;
    let lastHeight = PET_WINDOW_INITIAL_HEIGHT;
    const fitWindow = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        const height = petWindowHeight(root.scrollHeight);
        if (height === lastHeight) return;
        lastHeight = height;
        void petWindow.setSize(new LogicalSize(PET_WINDOW_WIDTH, height)).catch(() => {});
      });
    };
    const resizeObserver = new ResizeObserver(fitWindow);
    resizeObserver.observe(root);
    if (info) resizeObserver.observe(info);
    const mutationObserver = new MutationObserver(fitWindow);
    if (info) mutationObserver.observe(info, { subtree: true, childList: true, characterData: true });
    fitWindow();
    return () => {
      cancelAnimationFrame(frame);
      resizeObserver.disconnect();
      mutationObserver.disconnect();
    };
  }, []);

  React.useEffect(() => {
    let active = true;
    const syncVisibility = () => setDocumentVisible(!document.hidden);
    const atlas = new Image();
    atlas.onload = () => setAtlasReady(
      isValidPetAssetManifest() && atlas.naturalWidth === 1536 && atlas.naturalHeight === 2288,
    );
    atlas.onerror = () => setAtlasReady(false);
    atlas.src = pacePetAtlas;
    document.addEventListener("visibilitychange", syncVisibility);
    let stopSettings: (() => void) | undefined;
    void invoke<AppSettings>("get_settings").then((settings) => {
      setLanguage(settings.language);
      setAnimationEnabled(settings.animationEnabled);
    }).catch(() => {});
    void listen<AppSettings>("settings-updated", (event) => {
      setLanguage(event.payload.language);
      setAnimationEnabled(event.payload.animationEnabled);
    }).then((unsubscribe) => {
      if (active) stopSettings = unsubscribe;
      else unsubscribe();
    });
    let stop: (() => void) | undefined;
    void subscribePresentation((next) => {
      setResult(next);
      latestSnapshot.current = next.snapshot;
      setVisibleState(next.petState);
      if (celebrationTimer.current) clearTimeout(celebrationTimer.current);
      if (next.petState === "RESET_CELEBRATION") {
        celebrationTimer.current = setTimeout(
          () => setVisibleState(petStateForSnapshot(latestSnapshot.current)),
          2_000,
        );
      }
    }).then((unsubscribe) => {
      if (active) stop = unsubscribe;
      else unsubscribe();
    });
    return () => {
      active = false;
      stop?.();
      stopSettings?.();
      if (celebrationTimer.current) clearTimeout(celebrationTimer.current);
      document.removeEventListener("visibilitychange", syncVisibility);
      atlas.onload = null;
      atlas.onerror = null;
    };
  }, []);

  React.useEffect(() => {
    if (!animationEnabled || !documentVisible) return;
    const timer = globalThis.window.setInterval(() => setAnimationPhase((phase) => phase + 1), 14_000);
    return () => globalThis.window.clearInterval(timer);
  }, [animationEnabled, documentVisible]);

  React.useEffect(() => {
    let active = true;
    const readActivity = () => void invoke<CodexTaskActivity[]>("get_codex_task_activity")
      .then((activities) => { if (active) setTaskActivities(activities); })
      .catch(() => {});
    readActivity();
    const timer = globalThis.window.setInterval(readActivity, 1_500);
    return () => { active = false; globalThis.window.clearInterval(timer); };
  }, []);

  React.useEffect(() => {
    if (visibleTaskActivities.length < 2) {
      setTaskRotationIndex(0);
      return;
    }
    const timer = globalThis.window.setInterval(
      () => setTaskRotationIndex((index) => (index + 1) % visibleTaskActivities.length),
      8_000,
    );
    return () => globalThis.window.clearInterval(timer);
  }, [visibleTaskActivities.length]);

  const snapshot = result?.snapshot;
  const state = visibleState;
  const usageWindows = snapshot?.windows ?? [];
  const labels: Record<PetState, [string, string]> = {
    UNKNOWN: ["等待配额数据", "Waiting for quota data"],
    UNCERTAIN: ["数据需要确认", "Quota data needs checking"],
    RESTING: ["配额暂不可用", "Quota is unavailable"],
    ALARMED: ["用量偏快", "Usage is fast"],
    CAUTIOUS: ["用量稍快", "Usage is ahead"],
    CALM: ["节奏平稳", "Pace is steady"],
    PLAYFUL: ["余量充足", "Quota has room"],
    RESET_CELEBRATION: ["配额窗口已重置", "Quota window reset"],
  };
  const [zh, en] = labels[state];
  const taskActivity = taskActivityAt(visibleTaskActivities, taskRotationIndex);
  const clip = petClipForActivity(taskActivity?.status ?? null, state, animationPhase);
  const spriteRow = clip?.rowIndex ?? 0;
  const spriteFrames = clip?.frameCount ?? 1;
  const spriteDurationMs = clip ? (clip.frameCount / clip.fps) * 1_000 : 0;
  const taskStatusKey: Record<string, MessageKey> = {
    running: "taskRunning", needsInput: "taskNeedsInput", ready: "taskReady", interrupted: "taskInterrupted",
  };
  const taskStatus = taskActivity ? t(language, taskStatusKey[taskActivity.status] ?? "taskWaiting") : t(language, "taskWaiting");
  return <main ref={petRootRef} className={`pet-root${documentVisible ? "" : " pet-root-hidden"}${animationEnabled ? " pet-motion-enabled" : ""}`} data-tauri-drag-region="deep" aria-label="Codex Cat">
    {atlasReady && clip ? <div
      key={`${state}:${clip?.rowIndex ?? 0}`}
      className="pet-sprite"
      data-tauri-drag-region
      aria-hidden="true"
      onAnimationEnd={() => {
        if (state === "RESET_CELEBRATION") {
          if (celebrationTimer.current) clearTimeout(celebrationTimer.current);
          setVisibleState(petStateForSnapshot(latestSnapshot.current));
        }
      }}
      style={{
        backgroundImage: `url(${pacePetAtlas})`,
        backgroundPositionY: `${-spriteRow * PET_SPRITE_CELL_HEIGHT}px`,
        backgroundSize: `${PET_SPRITE_CELL_WIDTH * 8}px ${PET_SPRITE_CELL_HEIGHT * 11}px`,
        animationDuration: `${spriteDurationMs}ms`,
        animationTimingFunction: `steps(${spriteFrames})`,
        animationIterationCount: clip.loop ? "infinite" : 1,
        "--sprite-duration": `${spriteDurationMs}ms`,
        "--sprite-iterations": clip.loop ? "infinite" : 1,
        "--sprite-end": `${-spriteFrames * PET_SPRITE_CELL_WIDTH}px`,
      } as React.CSSProperties}
    /> : <img className="pet-sprite-fallback" src={pacePetStill} alt="" data-tauri-drag-region />}
    <section className="pet-info" data-tauri-drag-region>
      <p className="pet-name">CODEX CAT</p>
      <p className="pet-state">{language === "zh-CN" ? zh : en}</p>
      <p className="pet-task-status">{taskStatus}</p>
      {taskActivity?.title && <p className="pet-task-title" title={taskActivity.title}>
        {taskActivity.projectName && <span className="pet-project-name">{taskActivity.projectName} · </span>}
        {taskActivity.title}
      </p>}
      {usageWindows.map((item) => <p className="pet-usage" key={item.windowId}>
        {quotaProgressReadout(item.durationMinutes, item.usedPercent, item.analysis?.elapsedFraction ?? null, language)}
        <span className="pet-usage-limit"> · {item.limitName ?? item.key.limitId}</span>
      </p>)}
      {!snapshot && <p className="pet-usage">{language === "zh-CN" ? "等待连接" : "Connecting"}</p>}
    </section>
  </main>;
}

type PetState = PresentationResult["petState"];

const isPetWindow = new URLSearchParams(window.location.search).get("window") === "pet";
createRoot(document.getElementById("root")!).render(
  <React.StrictMode>{isPetWindow ? <PetWindow /> : <App />}</React.StrictMode>,
);
