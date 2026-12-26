import { Download, FolderOpen, Loader2, RefreshCw, RotateCcw, X } from "lucide-react";
import { formatBytes, type FfmpegDownloadState, type FfmpegProbeDto } from "../types";
import { IconButton, SectionLabel, SegmentedControl } from "./Controls";

interface SettingsModalProps {
  open: boolean;
  darkMode: boolean;
  batchOutputDir: string;
  mp4OutputDir: string;
  ffmpegPath: string;
  ffmpegStatus: FfmpegProbeDto | null;
  ffmpegProbing: boolean;
  ffmpegDownload: FfmpegDownloadState;
  managedFfmpegPath: string;
  configPath: string;
  onClose: () => void;
  onDarkModeChange: (dark: boolean) => void;
  onBatchOutputDirChange: (dir: string) => void;
  onPickBatchOutputDir: () => void;
  onMp4OutputDirChange: (dir: string) => void;
  onPickMp4OutputDir: () => void;
  onFfmpegPathChange: (p: string) => void;
  onPickFfmpeg: () => void;
  onProbeFfmpeg: () => void;
  onDownloadFfmpeg: () => void;
  onCancelDownloadFfmpeg: () => void;
  onOpenConfigDir: () => void;
  onResetDefaults: () => void;
}

function shortFfmpegVersion(version: string | null): string {
  if (!version) return "FFmpeg";
  const m = version.match(/ffmpeg\s+version\s+([^\s-]+)/i);
  if (m) return `FFmpeg ${m[1]}`;
  const idx = version.toLowerCase().indexOf("copyright");
  return (idx > 0 ? version.slice(0, idx) : version).trim();
}

export function SettingsModal({
  open,
  darkMode,
  batchOutputDir,
  mp4OutputDir,
  ffmpegPath,
  ffmpegStatus,
  ffmpegProbing,
  ffmpegDownload,
  managedFfmpegPath,
  configPath,
  onClose,
  onDarkModeChange,
  onBatchOutputDirChange,
  onPickBatchOutputDir,
  onMp4OutputDirChange,
  onPickMp4OutputDir,
  onFfmpegPathChange,
  onPickFfmpeg,
  onProbeFfmpeg,
  onDownloadFfmpeg,
  onCancelDownloadFfmpeg,
  onOpenConfigDir,
  onResetDefaults,
}: SettingsModalProps) {
  if (!open) return null;

  return (
    <div
      onClick={onClose}
      className="fixed inset-0 z-50 bg-[var(--scrim)] flex items-center justify-center p-4 animate-fade-in"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-[560px] max-h-[86vh] flex flex-col rounded-[6px] bg-[var(--editor-bg)] border border-[var(--border-strong)] shadow-[var(--shadow-popover)] overflow-hidden animate-modal-in"
      >
        {/* Header */}
        <div className="px-4 h-[40px] shrink-0 bg-[var(--workbench-bg)] border-b border-[var(--border)] flex items-center justify-between">
          <h2 className="text-[13px] font-semibold text-[var(--text)]">设置</h2>
          <IconButton onClick={onClose} title="关闭 (Esc)" className="w-[26px] h-[26px]">
            <X className="w-4 h-4" />
          </IconButton>
        </div>

        {/* Body (VS Code Settings page style) */}
        <div className="flex-1 overflow-y-auto px-5 py-4 space-y-4 bg-[var(--editor-bg)]">
          {/* General */}
          <section className="space-y-3">
            <SectionLabel>外观与通用</SectionLabel>
            <div className="pb-2.5 border-b border-[var(--border)] flex items-center justify-between gap-4">
              <p className="text-[13px] font-semibold text-[var(--text)]">颜色主题</p>
              <div className="w-[152px] shrink-0">
                <SegmentedControl
                  size="sm"
                  value={darkMode ? "dark" : "light"}
                  onChange={(v) => onDarkModeChange(v === "dark")}
                  options={[
                    { value: "light", label: "浅色" },
                    { value: "dark", label: "深色" },
                  ]}
                />
              </div>
            </div>

            <div className="space-y-1.5">
              <p className="text-[13px] font-semibold text-[var(--text)]">批量默认输出目录</p>
              <div className="flex items-center gap-1.5">
                <input
                  type="text"
                  value={batchOutputDir}
                  placeholder="留空则输出到批量根目录"
                  onChange={(e) => onBatchOutputDirChange(e.target.value)}
                  className="vsc-input h-[28px] flex-1 min-w-0 px-2.5 text-[12px] selectable"
                />
                {batchOutputDir && (
                  <IconButton
                    variant="secondary"
                    onClick={() => onBatchOutputDirChange("")}
                    title="清空"
                    className="w-[28px] h-[28px]"
                  >
                    <X className="w-3.5 h-3.5" />
                  </IconButton>
                )}
                <IconButton
                  variant="secondary"
                  onClick={onPickBatchOutputDir}
                  className="h-[28px] px-2.5 text-[12px]"
                >
                  <FolderOpen className="w-3.5 h-3.5" />
                  选择
                </IconButton>
              </div>
            </div>
          </section>

          {/* FFmpeg & MP4 */}
          <section className="space-y-3 pt-1 border-t border-[var(--border)]">
            <div className="pt-2">
              <SectionLabel>FFmpeg 引擎</SectionLabel>
            </div>
            <div className="space-y-1.5">
              <p className="text-[13px] font-semibold text-[var(--text)]">FFmpeg 路径</p>
              <div className="flex items-center gap-1.5">
                <input
                  type="text"
                  disabled={ffmpegDownload.active}
                  value={ffmpegPath}
                  placeholder="自动检测"
                  onChange={(e) => onFfmpegPathChange(e.target.value)}
                  className="vsc-input h-[28px] flex-1 min-w-0 px-2.5 text-[12px] selectable disabled:opacity-60"
                />
                {ffmpegPath && (
                  <IconButton
                    variant="secondary"
                    disabled={ffmpegDownload.active}
                    onClick={() => onFfmpegPathChange("")}
                    title="清空"
                    className="w-[28px] h-[28px]"
                  >
                    <X className="w-3.5 h-3.5" />
                  </IconButton>
                )}
                <IconButton
                  variant="secondary"
                  disabled={ffmpegDownload.active}
                  onClick={onPickFfmpeg}
                  className="h-[28px] px-2.5 text-[12px]"
                >
                  <FolderOpen className="w-3.5 h-3.5" />
                  选择
                </IconButton>
                <IconButton
                  variant="secondary"
                  disabled={ffmpegProbing || ffmpegDownload.active}
                  onClick={onProbeFfmpeg}
                  className="h-[28px] px-2.5 text-[12px]"
                >
                  {ffmpegProbing ? (
                    <Loader2 className="w-3.5 h-3.5 animate-spin" />
                  ) : (
                    <RefreshCw className="w-3.5 h-3.5" />
                  )}
                  检测
                </IconButton>
              </div>
              {ffmpegProbing ? (
                <p className="text-[11px] text-[var(--muted)]">正在检测...</p>
              ) : ffmpegStatus ? (
                <p
                  title={
                    ffmpegStatus.ok
                      ? `${ffmpegStatus.version ?? ""}\n${ffmpegStatus.path ?? ""}`.trim()
                      : ffmpegStatus.error ?? undefined
                  }
                  className="text-[11px] break-all selectable"
                  style={{ color: ffmpegStatus.ok ? "var(--success)" : "var(--warn)" }}
                >
                  {ffmpegStatus.ok
                    ? `✓ 已就绪 · ${shortFfmpegVersion(ffmpegStatus.version)}${ffmpegStatus.path ? `（${ffmpegStatus.path}）` : ""}`
                    : "⚠ 未检测到 FFmpeg"}
                </p>
              ) : null}

              {/* Managed one-click download */}
              <div
                className={`rounded-[5px] bg-[var(--workbench-bg)] border border-[var(--border)] space-y-2 ${
                  ffmpegDownload.active || ffmpegDownload.error ? "p-3" : "px-3 py-2"
                }`}
              >
                {ffmpegDownload.active ? (
                  <>
                    <div className="flex items-center justify-between gap-2 text-[12px]">
                      <div className="flex items-center gap-1.5 min-w-0">
                        <Loader2 className="w-3.5 h-3.5 text-[var(--primary)] animate-spin shrink-0" />
                        <span className="font-medium text-[var(--text)] truncate">
                          {ffmpegDownload.stage || "正在下载..."}
                        </span>
                      </div>
                      <button
                        type="button"
                        onClick={onCancelDownloadFfmpeg}
                        className="text-[11.5px] text-[var(--error)] hover:underline shrink-0 cursor-pointer"
                      >
                        取消
                      </button>
                    </div>
                    <div className="h-[5px] w-full rounded-full bg-[var(--surface-hover)] overflow-hidden">
                      <div
                        className="h-full bg-[var(--primary)] transition-all duration-150"
                        style={{
                          width: `${Math.min(100, Math.max(2, ffmpegDownload.percent))}%`,
                        }}
                      />
                    </div>
                    <div className="flex items-center justify-between gap-2 text-[11px] text-[var(--muted)] tabular-nums">
                      <span className="truncate">{ffmpegDownload.source || "自动选源"}</span>
                      <span className="shrink-0 font-mono-num">
                        {ffmpegDownload.totalBytes > 0
                          ? `${formatBytes(ffmpegDownload.downloadedBytes)} / ${formatBytes(ffmpegDownload.totalBytes)}`
                          : `${ffmpegDownload.percent.toFixed(0)}%`}
                        {ffmpegDownload.speedBps > 0
                          ? ` · ${(ffmpegDownload.speedBps / (1024 * 1024)).toFixed(2)} MB/s`
                          : ""}
                      </span>
                    </div>
                  </>
                ) : (
                  <div className="flex items-center justify-between gap-2">
                    <div className="min-w-0 flex-1">
                      <p className="text-[12px] font-medium text-[var(--text)]">内置 FFmpeg</p>
                      <p
                        title={
                          managedFfmpegPath ||
                          "%LOCALAPPDATA%\\TifToAviConverter\\bin\\ffmpeg.exe"
                        }
                        className="text-[11px] text-[var(--muted)] truncate font-mono-num selectable"
                      >
                        缓存位置：{managedFfmpegPath || "%LOCALAPPDATA%\\TifToAviConverter\\bin\\ffmpeg.exe"}
                      </p>
                    </div>
                    <IconButton
                      variant={ffmpegStatus?.ok ? "secondary" : "primary"}
                      onClick={onDownloadFfmpeg}
                      className="h-[26px] px-3 text-[12px] font-medium shrink-0"
                    >
                      <Download className="w-3.5 h-3.5" />
                      {ffmpegDownload.error
                        ? "重试下载"
                        : ffmpegStatus?.ok
                          ? "重新下载"
                          : "一键下载"}
                    </IconButton>
                  </div>
                )}

                {!ffmpegDownload.active && ffmpegDownload.error && (
                  <p className="text-[11px] text-[var(--error)] whitespace-pre-wrap break-all leading-snug">
                    下载失败：{ffmpegDownload.error}
                  </p>
                )}
              </div>
            </div>

            <div className="space-y-1.5">
              <p className="text-[13px] font-semibold text-[var(--text)]">MP4 默认输出目录</p>
              <div className="flex items-center gap-1.5">
                <input
                  type="text"
                  value={mp4OutputDir}
                  placeholder="留空则与源 AVI 同目录"
                  onChange={(e) => onMp4OutputDirChange(e.target.value)}
                  className="vsc-input h-[28px] flex-1 min-w-0 px-2.5 text-[12px] selectable"
                />
                {mp4OutputDir && (
                  <IconButton
                    variant="secondary"
                    onClick={() => onMp4OutputDirChange("")}
                    title="清空"
                    className="w-[28px] h-[28px]"
                  >
                    <X className="w-3.5 h-3.5" />
                  </IconButton>
                )}
                <IconButton
                  variant="secondary"
                  onClick={onPickMp4OutputDir}
                  className="h-[28px] px-2.5 text-[12px]"
                >
                  <FolderOpen className="w-3.5 h-3.5" />
                  选择
                </IconButton>
              </div>
            </div>
          </section>

          {/* Storage */}
          <section className="pt-3 border-t border-[var(--border)]">
            <SectionLabel>配置文件</SectionLabel>
            <div className="mt-1.5 flex items-center gap-1.5">
              <div className="flex-1 min-w-0 h-[28px] px-2.5 rounded-[4px] bg-[var(--workbench-bg)] border border-[var(--border)] flex items-center font-mono-num text-[11px] text-[var(--text-secondary)] truncate selectable">
                {configPath}
              </div>
              <IconButton
                variant="secondary"
                onClick={onOpenConfigDir}
                className="h-[28px] px-2.5 text-[12px] shrink-0"
              >
                <FolderOpen className="w-3.5 h-3.5" />
                打开目录
              </IconButton>
            </div>
          </section>
        </div>

        {/* Footer */}
        <div className="px-4 h-[42px] shrink-0 border-t border-[var(--border)] bg-[var(--workbench-bg)] flex items-center justify-between">
          <span className="text-[11.5px] text-[var(--muted)]">
            TIF → AVI / MP4 Converter · v0.3.0
          </span>
          <IconButton
            variant="secondary"
            onClick={onResetDefaults}
            className="h-[26px] px-2.5 text-[12px]"
          >
            <RotateCcw className="w-3.5 h-3.5" />
            恢复默认参数
          </IconButton>
        </div>
      </div>
    </div>
  );
}
