export function quotaWindowLabel(durationMinutes: number | null, language: "zh-CN" | "en"): string {
  if (!durationMinutes || durationMinutes < 1) return language === "zh-CN" ? "配额窗口" : "Quota window";
  if (durationMinutes === 300) return language === "zh-CN" ? "5 小时" : "5h";
  if (durationMinutes === 10_080) return language === "zh-CN" ? "1 周" : "1 week";
  if (durationMinutes % 10_080 === 0) {
    const weeks = durationMinutes / 10_080;
    return language === "zh-CN" ? `${weeks} 周` : `${weeks} weeks`;
  }
  if (durationMinutes % 1_440 === 0) {
    const days = durationMinutes / 1_440;
    return language === "zh-CN" ? `${days} 天` : `${days} days`;
  }
  if (durationMinutes % 60 === 0) {
    const hours = durationMinutes / 60;
    return language === "zh-CN" ? `${hours} 小时` : `${hours}h`;
  }
  return language === "zh-CN" ? `${durationMinutes} 分钟` : `${durationMinutes}m`;
}

export function quotaProgressReadout(
  durationMinutes: number | null,
  usedPercent: number,
  elapsedFraction: number | null,
  language: "zh-CN" | "en",
): string {
  const window = quotaWindowLabel(durationMinutes, language);
  const usage = `${usedPercent.toFixed(0)}%`;
  const time = elapsedFraction != null && Number.isFinite(elapsedFraction)
    ? `${(elapsedFraction * 100).toFixed(0)}%`
    : language === "zh-CN" ? "暂不可用" : "Unavailable";
  return language === "zh-CN"
    ? `${window} · 用量 ${usage} · 时间 ${time}`
    : `${window} · Usage ${usage} · Time ${time}`;
}
