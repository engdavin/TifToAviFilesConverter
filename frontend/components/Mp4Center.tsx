import {
  AlertTriangle,
  CheckCircle2,
  ChevronRight,
  Download,
  FileVideo,
  FolderOpen,
  Loader2,
  Play,
  Plus,
  Settings,
  X,
} from "lucide-react";
import { formatBytes, type FfmpegDownloadState, type FfmpegProbeDto, type Mp4QueueItem } from "../types";
import { Badge, IconButton } from "./Controls";

interface Mp4CenterProps {
  items: Mp4QueueItem[];
  item: Mp4QueueItem | null;
  running: boolean;
  ffmpegStatus: FfmpegProbeDto | null;
  ffmpegDownload: FfmpegDownloadState;
  onSelectTab: (id: string) => void;
  onCloseTab: (id: string) => void;
  onPickFiles: () => void;
  onPickFolder: () => void;
  onPlayVideo: (path: string) => void;
  onOpenDir: (path: string) => void;
  onDownloadFfmpeg: () => void;
  onCancelDownloadFfmpeg: () => void;
  onOpenSettings: () => void;
}

export function Mp4Center({
  items,
  item,
  running,
  ffmpegStatus,
  ffmpegDownload,
  onSelectTab,
  onCloseTab,
  onPickFiles,
  onPickFolder,
  onPlayVideo,
  onOpenDir,
  onDownloadFfmpeg,
  onCancelDownloadFfmpeg,
  onOpenSettings,
}: Mp4CenterProps) {
  return (
    <main className="flex-1 min-w-0 h-full bg-[var(--editor-bg)] flex flex-col">
      {/* VS Code Editor Tab Bar */}
      {items.length > 0 && (
        <div className="h-[35px] shrink-0 bg-[var(--workbench-bg)] border-b border-[var(--border)] flex items-stretch overflow-x-auto">
          {items.map((tab) => {
            const active = tab.id === item?.id;
            return (
              <div
                key={tab.id}
                onClick={() => onSelectTab(tab.id)}
                title={tab.inputPath}
                className={`group relative h-full px-3 flex items-center gap-1.5 border-r border-[var(--border)] shrink-0 cursor-pointer transition-colors max-w-[200px] ${
                  active
                    ? "bg-[var(--editor-bg)] text-[var(--text)]"
                    : "bg-[var(--workbench-bg)] text-[var(--muted)] hover:bg-[var(--surface-subtle)] hover:text-[var(--text)]"
                }`}
              >
                {active && (
                  <span className="absolute inset-x-0 top-0 h-[2px] bg-[var(--primary)]" />
                )}
                <FileVideo
                  className={`w-3.5 h-3.5 shrink-0 ${
                    active ? "text-[var(--primary)]" : "text-[var(--muted)]"
                  }`}
                />
                <span className="text-[12px] truncate">{tab.fileName}</span>
                {!running && (
                  <button
                    type="button"
                    title="关闭标签页"
                    onClick={(e) => {
                      e.stopPropagation();
                      onCloseTab(tab.id);
                    }}
                    className={`ml-0.5 w-4 h-4 rounded-[3px] flex items-center justify-center hover:bg-[var(--surface-hover)] cursor-pointer transition-opacity shrink-0 ${
                      active ? "opacity-70 hover:opacity-100" : "opacity-0 group-hover:opacity-100"
                    }`}
                  >
                    <X className="w-3 h-3" />
                  </button>
                )}
              </div>
            );
          })}
        </div>
      )}

      {/* Breadcrumbs Bar */}
      {item && (
        <div className="h-[24px] shrink-0 px-3 bg-[var(--editor-bg)] border-b border-[var(--border-subtle)] flex items-center justify-between gap-3 text-[11.5px] text-[var(--muted)]">
          <div className="flex items-center gap-1 min-w-0 truncate">
            <span>AVI → MP4</span>
            <ChevronRight className="w-3 h-3 shrink-0 opacity-70" />
            <span className="font-mono-num text-[var(--text-secondary)] truncate">
              {item.fileName}
            </span>
          </div>
          {item.info && (
            <span className="font-mono-num shrink-0 whitespace-nowrap">
              {item.info.info.codec} · {item.info.info.width}×{item.info.info.height} ·{" "}
              {formatBytes(item.info.info.file_size_bytes)}
            </span>
          )}
        </div>
      )}

      {/* White Editor Canvas */}
      <div className="flex-1 min-h-0 flex items-center justify-center p-6 overflow-y-auto bg-[var(--editor-bg)]">
        {!item ? (
          <div className="w-full max-w-[520px] px-4 py-8">
            <h1 className="text-[26px] font-light tracking-[-0.01em] text-[var(--text)]">
              AVI 无损转 MP4
            </h1>
            <p className="mt-1.5 text-[14px] text-[var(--muted)]">
              支持单个或多个 .avi 视频批量转换，自动识别源编码并推荐最佳无损封装方案。
            </p>
            <div className="mt-6 flex flex-wrap items-center gap-2.5">
              <IconButton
                variant="primary"
                onClick={onPickFiles}
                className="h-[32px] px-4 text-[12.5px] font-medium"
              >
                <Plus className="w-3.5 h-3.5" />
                选择 AVI 文件
              </IconButton>
              <IconButton
                variant="secondary"
                onClick={onPickFolder}
                className="h-[32px] px-4 text-[12.5px]"
              >
                <FolderOpen className="w-3.5 h-3.5" />
                选择含 AVI 目录
              </IconButton>
            </div>
            <div className="mt-7 pt-4 border-t border-[var(--border)] space-y-1.5 text-[12px] text-[var(--muted)]">
              <p>
                <strong className="text-[var(--text-secondary)]">视觉无损 (CRF 17)</strong>：肉眼几乎无损，Windows / PPT / 微信 / 浏览器全兼容
              </p>
              <p>
                <strong className="text-[var(--text-secondary)]">数学无损 (CRF 0)</strong>：像素级 100% 无损存档，推荐 VLC / PotPlayer 播放
              </p>
              <p>
                <strong className="text-[var(--text-secondary)]">极速封装 (-c copy)</strong>：零重编码秒级完成，仅推荐 H.264 / DIVX / XVID 源
              </p>
            </div>
          </div>
        ) : (
          <div className="w-full max-w-[620px] rounded-[6px] bg-[var(--workbench-bg)] border border-[var(--border)] p-5">
            <div className="flex items-start justify-between gap-3">
              <div className="min-w-0">
                <h2 className="text-[16px] font-semibold text-[var(--text)] truncate">
                  {item.fileName}
                </h2>
                <p className="mt-1 font-mono-num text-[11px] text-[var(--muted)] truncate selectable">
                  {item.inputPath}
                </p>
              </div>
              {item.info && (
                <Badge tone={item.info.remux_safe ? "success" : "primary"}>
                  {item.info.info.codec}
                </Badge>
              )}
            </div>

            <div className="mt-4">
              {item.scanning ? (
                <div className="flex items-center gap-2 text-[var(--text-secondary)] py-8 justify-center">
                  <Loader2 className="w-4 h-4 text-[var(--primary)] animate-spin" />
                  <span>正在解析 AVI 视频头信息...</span>
                </div>
              ) : item.info ? (
                <>
                  <div className="grid grid-cols-2 sm:grid-cols-3 gap-2">
                    {[
                      {
                        label: "分辨率",
                        value: `${item.info.info.width} × ${item.info.info.height}`,
                      },
                      { label: "总帧数", value: `${item.info.info.frame_count} 帧` },
                      {
                        label: "帧率",
                        value:
                          item.info.info.fps > 0 ? `${item.info.info.fps.toFixed(2)} FPS` : "--",
                      },
                      {
                        label: "预计时长",
                        value:
                          item.info.info.fps > 0 && item.info.info.frame_count > 0
                            ? `${(item.info.info.frame_count / item.info.info.fps).toFixed(2)} s`
                            : "--",
                      },
                      { label: "源体积", value: formatBytes(item.info.info.file_size_bytes) },
                      { label: "音频轨", value: item.info.info.has_audio ? "含音频" : "无音频" },
                    ].map((m) => (
                      <div
                        key={m.label}
                        className="rounded-[4px] bg-[var(--editor-bg)] border border-[var(--border)] px-3 py-2"
                      >
                        <span className="text-[11px] text-[var(--muted)]">{m.label}</span>
                        <p className="mt-0.5 font-mono-num text-[13px] font-semibold text-[var(--text)]">
                          {m.value}
                        </p>
                      </div>
                    ))}
                  </div>

                  <div
                    className={`mt-3 rounded-[4px] px-3 py-2 text-[12px] flex items-start gap-2 border ${
                      item.info.raw_uncompressed
                        ? "bg-[var(--warn-soft)] border-[var(--warn-accent)]/40 text-[var(--warn)]"
                        : item.info.remux_safe
                          ? "bg-[var(--success-soft)] border-[var(--success)]/35 text-[var(--success)]"
                          : "bg-[var(--primary-soft)] border-[var(--primary-border)] text-[var(--primary)]"
                    }`}
                  >
                    {item.info.raw_uncompressed ? (
                      <AlertTriangle className="w-4 h-4 shrink-0 mt-0.5" />
                    ) : (
                      <CheckCircle2 className="w-4 h-4 shrink-0 mt-0.5" />
                    )}
                    <span>
                      {item.info.raw_uncompressed
                        ? "无压缩原始流，不支持零重编码封装；请选择「视觉无损」或「数学无损」模式。"
                        : item.info.remux_safe
                          ? "该编码兼容 MP4 容器，可直接使用「极速无损封装」秒级完成。"
                          : "该编码在 MP4 容器中通用播放器兼容性较差，推荐使用「视觉无损 (CRF 17)」或「数学无损 (CRF 0)」。"}
                    </span>
                  </div>
                </>
              ) : (
                <div className="rounded-[4px] bg-[var(--warn-soft)] border border-[var(--warn-accent)]/40 px-3 py-2 text-[12px] text-[var(--warn)]">
                  未能解析 AVI 头信息（仍可交给 FFmpeg 尝试转换）：{item.scanError}
                </div>
              )}
            </div>

            <div className="mt-4 pt-3 border-t border-[var(--border)]">
              <span className="text-[11px] text-[var(--muted)] block mb-1">输出路径</span>
              <div className="px-2.5 py-1.5 rounded-[4px] bg-[var(--editor-bg)] border border-[var(--border)] font-mono-num text-[11.5px] text-[var(--text-secondary)] break-all selectable">
                {item.outputMp4}
              </div>
            </div>

            {item.status === "done" && item.result && (
              <div className="mt-3 rounded-[4px] bg-[var(--success-soft)] border border-[var(--success)]/40 px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-2">
                <div className="text-[12px] font-semibold text-[var(--success)] tabular-nums">
                  转换完成 · {formatBytes(item.result.output_size_bytes)}（原体积{" "}
                  {item.result.source_size_bytes > 0
                    ? (
                        (item.result.output_size_bytes / item.result.source_size_bytes) *
                        100
                      ).toFixed(1)
                    : "100.0"}
                  %）
                </div>
                <div className="flex items-center gap-1.5">
                  <IconButton
                    variant="primary"
                    onClick={() => onPlayVideo(item.result!.output_mp4)}
                    className="h-[26px] px-2.5 text-[12px]"
                  >
                    <Play className="w-3 h-3" />
                    播放 MP4
                  </IconButton>
                  <IconButton
                    variant="secondary"
                    onClick={() => onOpenDir(item.result!.output_mp4)}
                    className="h-[26px] px-2.5 text-[12px]"
                  >
                    <FolderOpen className="w-3 h-3" />
                    打开目录
                  </IconButton>
                </div>
              </div>
            )}

            {item.status === "failed" && item.errorMsg && (
              <div className="mt-3 rounded-[4px] bg-[var(--error-soft)] border border-[var(--error)]/40 px-3.5 py-2.5 text-[12px] text-[var(--error)] space-y-2.5">
                <p className="selectable">转换失败：{item.errorMsg}</p>
                {(ffmpegDownload.active || !ffmpegStatus?.ok) && (
                  <div className="pt-2 border-t border-[var(--error)]/20">
                    {ffmpegDownload.active ? (
                      <div className="space-y-1.5 text-[var(--text)]">
                        <div className="flex items-center justify-between gap-2 text-[11.5px]">
                          <span className="flex items-center gap-1.5 min-w-0">
                            <Loader2 className="w-3.5 h-3.5 text-[var(--primary)] animate-spin shrink-0" />
                            <span className="truncate">
                              {ffmpegDownload.stage || "正在下载 FFmpeg..."}
                            </span>
                          </span>
                          <span className="flex items-center gap-2 shrink-0 tabular-nums">
                            <span className="text-[var(--muted)] font-mono-num">
                              {ffmpegDownload.percent.toFixed(0)}%
                              {ffmpegDownload.speedBps > 0
                                ? ` · ${(ffmpegDownload.speedBps / (1024 * 1024)).toFixed(2)} MB/s`
                                : ""}
                            </span>
                            <button
                              type="button"
                              onClick={onCancelDownloadFfmpeg}
                              className="text-[var(--error)] hover:underline cursor-pointer"
                            >
                              取消
                            </button>
                          </span>
                        </div>
                        <div className="h-[4px] w-full rounded-full bg-[var(--editor-bg)] overflow-hidden">
                          <div
                            className="h-full bg-[var(--primary)] transition-all duration-150"
                            style={{
                              width: `${Math.min(100, Math.max(2, ffmpegDownload.percent))}%`,
                            }}
                          />
                        </div>
                      </div>
                    ) : (
                      <div className="flex flex-wrap items-center gap-2">
                        <IconButton
                          variant="primary"
                          onClick={onDownloadFfmpeg}
                          className="h-[26px] px-3 text-[12px] font-medium"
                        >
                          <Download className="w-3.5 h-3.5" />
                          <span>
                            {ffmpegDownload.error
                              ? "重试下载 FFmpeg"
                              : "一键自动下载 FFmpeg (~28 MB)"}
                          </span>
                        </IconButton>
                        <IconButton
                          variant="secondary"
                          onClick={onOpenSettings}
                          className="h-[26px] px-2.5 text-[12px]"
                        >
                          <Settings className="w-3.5 h-3.5" />
                          <span>打开设置</span>
                        </IconButton>
                        {ffmpegDownload.error && (
                          <span className="text-[11px] text-[var(--error)] break-all">
                            {ffmpegDownload.error}
                          </span>
                        )}
                      </div>
                    )}
                  </div>
                )}
              </div>
            )}
          </div>
        )}
      </div>
    </main>
  );
}
