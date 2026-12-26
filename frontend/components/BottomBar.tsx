import {
  Copy,
  Download,
  FolderOpen,
  Loader2,
  Play,
  RefreshCw,
  Terminal,
  Trash2,
  X,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type {
  AppMode,
  FfmpegDownloadState,
  FfmpegProbeDto,
  LogEntry,
  LogFilter,
  OutcomeSummary,
} from "../types";
import { Badge, IconButton, StatusDot } from "./Controls";

interface BottomBarProps {
  mode: AppMode;
  running: boolean;
  scanning: boolean;
  ready: boolean;
  readyCount: number;
  summaryText: string;
  progressPercent: number;
  progressText: string;
  outcome: OutcomeSummary | null;
  ffmpegStatus: FfmpegProbeDto | null;
  ffmpegDownload: FfmpegDownloadState;
  logs: LogEntry[];
  logOpen: boolean;
  logFilter: LogFilter;
  onToggleLog: () => void;
  onLogFilterChange: (f: LogFilter) => void;
  onClearLogs: () => void;
  onCopyLogs: () => void;
  onExportLogs: () => void;
  onOpenSettings: () => void;
  onStartExport: () => void;
  onRetryFailed: () => void;
  onCancelExport: () => void;
  onPlayVideo: (path: string) => void;
  onOpenDir: (path: string) => void;
  onShowDetails: () => void;
}

export function BottomBar({
  mode,
  running,
  scanning,
  ready,
  readyCount,
  summaryText,
  progressPercent,
  progressText,
  outcome,
  ffmpegStatus,
  ffmpegDownload,
  logs,
  logOpen,
  logFilter,
  onToggleLog,
  onLogFilterChange,
  onClearLogs,
  onCopyLogs,
  onExportLogs,
  onOpenSettings,
  onStartExport,
  onRetryFailed,
  onCancelExport,
  onPlayVideo,
  onOpenDir,
  onShowDetails,
}: BottomBarProps) {
  const [drawerHeight, setDrawerHeight] = useState(165);
  const logEndRef = useRef<HTMLDivElement>(null);
  const warnCount = logs.filter((l) => l.level === "WARN" || l.level === "ERROR").length;
  const errCount = logs.filter((l) => l.level === "ERROR").length;
  const filteredLogs = logs.filter((l) => {
    if (logFilter === "all") return true;
    if (logFilter === "warn") return l.level === "WARN" || l.level === "ERROR";
    return l.level === "ERROR";
  });

  useEffect(() => {
    if (logOpen) {
      logEndRef.current?.scrollIntoView({ behavior: "smooth" });
    }
  }, [logs.length, logOpen]);

  const startResize = (e: React.PointerEvent<HTMLDivElement>) => {
    const startY = e.clientY;
    const startH = drawerHeight;
    const move = (ev: PointerEvent) => {
      const next = Math.min(380, Math.max(96, startH + (startY - ev.clientY)));
      setDrawerHeight(next);
    };
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };

  const ctaLabel =
    mode === "tif"
      ? readyCount > 1
        ? `全部导出 (${readyCount})`
        : "开始导出"
      : readyCount > 1
        ? `全部转 MP4 (${readyCount})`
        : "开始转 MP4";

  return (
    <footer className="shrink-0 flex flex-col">
      {/* Integrated VS Code Bottom Panel (Output / Warnings / Errors) */}
      {logOpen && (
        <div className="border-t border-[var(--border)] bg-[var(--editor-bg)] flex flex-col">
          <div
            onPointerDown={startResize}
            title="拖动调整面板高度"
            className="h-[3px] cursor-ns-resize hover:bg-[var(--primary)]/50 transition-colors"
          />
          <div className="h-[32px] px-3 flex items-center justify-between gap-2 border-b border-[var(--border-subtle)]">
            <div className="h-full flex items-stretch gap-4">
              {(
                [
                  { id: "all", label: `输出`, count: logs.length },
                  { id: "warn", label: `警告`, count: warnCount },
                  { id: "error", label: `错误`, count: errCount },
                ] as const
              ).map((tab) => {
                const active = logFilter === tab.id;
                return (
                  <button
                    key={tab.id}
                    type="button"
                    onClick={() => onLogFilterChange(tab.id)}
                    className={`relative h-full inline-flex items-center gap-1.5 text-[11px] uppercase tracking-[0.04em] cursor-pointer transition-colors ${
                      active
                        ? "text-[var(--text)] font-semibold"
                        : "text-[var(--muted)] hover:text-[var(--text)]"
                    }`}
                  >
                    <span>{tab.label}</span>
                    {tab.count > 0 && (
                      <span
                        className={`px-1.5 h-[15px] rounded-full text-[10px] font-semibold flex items-center tabular-nums ${
                          tab.id === "error" && tab.count > 0
                            ? "bg-[var(--error-soft)] text-[var(--error)]"
                            : tab.id === "warn" && tab.count > 0
                              ? "bg-[var(--warn-soft)] text-[var(--warn)]"
                              : "bg-[var(--surface-hover)] text-[var(--muted)]"
                        }`}
                      >
                        {tab.count}
                      </span>
                    )}
                    {active && (
                      <span className="absolute inset-x-0 bottom-0 h-[1.5px] bg-[var(--primary)]" />
                    )}
                  </button>
                );
              })}
            </div>

            <div className="flex items-center gap-0.5">
              <IconButton
                disabled={logs.length === 0}
                onClick={onCopyLogs}
                title="复制全部日志"
                className="w-[24px] h-[24px]"
              >
                <Copy className="w-3.5 h-3.5" />
              </IconButton>
              <IconButton
                disabled={logs.length === 0}
                onClick={onExportLogs}
                title="导出日志"
                className="w-[24px] h-[24px]"
              >
                <Download className="w-3.5 h-3.5" />
              </IconButton>
              <IconButton
                disabled={logs.length === 0}
                onClick={onClearLogs}
                title="清空日志"
                className="w-[24px] h-[24px]"
              >
                <Trash2 className="w-3.5 h-3.5" />
              </IconButton>
              <IconButton onClick={onToggleLog} title="关闭面板" className="w-[24px] h-[24px]">
                <X className="w-3.5 h-3.5" />
              </IconButton>
            </div>
          </div>

          <div
            style={{ height: drawerHeight }}
            className="px-3.5 py-2 overflow-y-auto space-y-1 bg-[var(--editor-bg)] selectable"
          >
            {filteredLogs.length === 0 ? (
              <p className="text-[11.5px] text-[var(--muted)] py-1">暂无匹配输出。</p>
            ) : (
              filteredLogs.map((e) => {
                const tone =
                  e.level === "WARN"
                    ? "warn"
                    : e.level === "ERROR"
                      ? "error"
                      : e.level === "SUCCESS"
                        ? "success"
                        : "primary";
                const tag = e.level === "SUCCESS" ? "OK" : e.level;
                return (
                  <div key={e.id} className="flex items-start gap-2 text-[11.5px] leading-relaxed">
                    <span className="font-mono-num text-[var(--muted)] shrink-0 mt-0.5">
                      {e.time}
                    </span>
                    <div className="shrink-0 mt-[2px]">
                      <Badge tone={tone}>{tag}</Badge>
                    </div>
                    <span className="font-mono-num text-[var(--text)] break-all">{e.message}</span>
                  </div>
                );
              })
            )}
            <div ref={logEndRef} />
          </div>
        </div>
      )}

      {/* Compact VS Code Status & Action Bar */}
      <div
        className={`h-[36px] px-3 border-t border-[var(--border)] flex items-center justify-between gap-3 transition-colors ${
          running ? "bg-[var(--primary-soft)]" : "bg-[var(--workbench-bg)]"
        }`}
      >
        {/* Left status indicators */}
        <div className="flex items-center gap-2.5 min-w-0 flex-1 text-[12px]">
          {running ? (
            <>
              <StatusDot tone="primary" pulse />
              <span className="font-mono-num font-semibold text-[var(--primary)] shrink-0">
                {Math.round(progressPercent)}%
              </span>
              <div className="w-[150px] h-[4px] rounded-full bg-[var(--border)] overflow-hidden shrink-0">
                <div
                  className="h-full bg-[var(--primary)] transition-[width] duration-150"
                  style={{ width: `${Math.min(100, Math.max(2, progressPercent))}%` }}
                />
              </div>
              <span className="text-[var(--text-secondary)] truncate tabular-nums">
                {progressText}
              </span>
            </>
          ) : outcome ? (
            <>
              <StatusDot
                tone={outcome.failed === 0 ? "success" : outcome.succeeded > 0 ? "warn" : "error"}
              />
              <span
                className="font-medium truncate"
                style={{
                  color:
                    outcome.failed === 0
                      ? "var(--success)"
                      : outcome.succeeded > 0
                        ? "var(--warn)"
                        : "var(--error)",
                }}
              >
                {outcome.failed === 0
                  ? outcome.totalJobs === 1
                    ? "导出完成"
                    : `批量完成 · ${outcome.succeeded} 个任务全部成功`
                  : `导出结束 · 成功 ${outcome.succeeded} · 失败 ${outcome.failed}`}
              </span>
            </>
          ) : scanning ? (
            <>
              <Loader2 className="w-3.5 h-3.5 text-[var(--primary)] animate-spin shrink-0" />
              <span className="text-[var(--text-secondary)]">
                {mode === "tif" ? "正在扫描图像序列..." : "正在解析 AVI 视频..."}
              </span>
            </>
          ) : (
            <>
              <StatusDot tone={ready ? "success" : "neutral"} />
              <span className="text-[var(--text-secondary)] truncate tabular-nums">
                {summaryText}
              </span>
            </>
          )}

          <span className="hidden sm:inline-block w-px h-3 bg-[var(--border)] shrink-0" />
          <button
            type="button"
            onClick={onOpenSettings}
            title={
              ffmpegDownload.active
                ? `${ffmpegDownload.stage}（点击查看详情或取消）`
                : "点击配置或一键下载 FFmpeg"
            }
            className="hidden sm:inline-flex items-center gap-1 text-[11px] text-[var(--muted)] hover:text-[var(--text)] whitespace-nowrap cursor-pointer shrink-0 tabular-nums"
          >
            {ffmpegDownload.active ? (
              <>
                <Loader2 className="w-3 h-3 text-[var(--primary)] animate-spin shrink-0" />
                <span className="text-[var(--primary)]">
                  FFmpeg 下载中 {ffmpegDownload.percent.toFixed(0)}%
                </span>
              </>
            ) : (
              <>
                <StatusDot tone={ffmpegStatus?.ok ? "success" : "warn"} />
                <span>{ffmpegStatus?.ok ? "FFmpeg 就绪" : "FFmpeg 未配置"}</span>
              </>
            )}
          </button>
        </div>

        {/* Right actions */}
        <div className="flex items-center gap-1.5 shrink-0">
          <IconButton
            active={logOpen}
            onClick={onToggleLog}
            title="切换输出日志面板"
            className="h-[24px] px-2 text-[11.5px]"
          >
            <Terminal className="w-3 h-3" />
            <span className="tabular-nums">输出 ({logs.length})</span>
            {errCount > 0 && <span className="w-1.5 h-1.5 rounded-full bg-[var(--error)]" />}
          </IconButton>

          {running ? (
            <IconButton
              variant="danger"
              onClick={onCancelExport}
              className="h-[25px] px-3 text-[12px] font-medium"
            >
              <X className="w-3 h-3" />
              <span>取消</span>
            </IconButton>
          ) : outcome ? (
            <>
              <IconButton
                variant="secondary"
                onClick={onShowDetails}
                className="h-[25px] px-2.5 text-[12px]"
              >
                详情
              </IconButton>
              {outcome.lastDir && (
                <IconButton
                  variant="secondary"
                  onClick={() =>
                    onOpenDir(
                      outcome.totalJobs === 1 && outcome.lastVideo
                        ? outcome.lastVideo
                        : outcome.lastDir,
                    )
                  }
                  className="h-[25px] px-2.5 text-[12px]"
                >
                  <FolderOpen className="w-3 h-3" />
                  <span>打开目录</span>
                </IconButton>
              )}
              {outcome.failed > 0 ? (
                <IconButton
                  variant="primary"
                  onClick={onRetryFailed}
                  className="h-[25px] px-3 text-[12px] font-medium"
                >
                  <RefreshCw className="w-3 h-3" />
                  <span>仅重试失败</span>
                </IconButton>
              ) : outcome.totalJobs === 1 && outcome.lastVideo ? (
                <IconButton
                  variant="primary"
                  onClick={() => onPlayVideo(outcome.lastVideo)}
                  className="h-[25px] px-3 text-[12px] font-medium"
                >
                  <Play className="w-3 h-3" />
                  <span>播放视频</span>
                </IconButton>
              ) : (
                <IconButton
                  variant="primary"
                  disabled={!ready}
                  onClick={onStartExport}
                  className="h-[25px] px-3 text-[12px] font-medium"
                >
                  <Play className="w-3 h-3" />
                  <span>重新导出</span>
                </IconButton>
              )}
            </>
          ) : (
            <IconButton
              variant="primary"
              disabled={!ready || scanning}
              onClick={onStartExport}
              className="h-[25px] px-3.5 text-[12px] font-medium"
            >
              <Play className="w-3 h-3" />
              <span>{ctaLabel}</span>
            </IconButton>
          )}
        </div>
      </div>
    </footer>
  );
}
