import { AlertTriangle, Download, ExternalLink, MoreHorizontal } from "lucide-react";
import {
  baseName,
  dirName,
  joinDirAndFile,
  MP4_MODE_OPTIONS,
  MP4_PRESET_OPTIONS,
  type FfmpegDownloadState,
  type FfmpegProbeDto,
  type Mp4Mode,
  type Mp4Preset,
  type Mp4QueueItem,
} from "../types";
import {
  AccordionSection,
  FieldLabel,
  IconButton,
  SegmentedControl,
  StatusDot,
  ToggleRow,
} from "./Controls";

interface Mp4InspectorProps {
  item: Mp4QueueItem | null;
  queueCount: number;
  running: boolean;
  defaults: {
    mode: Mp4Mode;
    preset: Mp4Preset;
    faststart: boolean;
    keepAudio: boolean;
    keepSourceAvi: boolean;
  };
  ffmpegStatus: FfmpegProbeDto | null;
  ffmpegProbing: boolean;
  ffmpegDownload: FfmpegDownloadState;
  onUpdateItem: (id: string, patch: Partial<Mp4QueueItem>) => void;
  onUpdateDefaults: (patch: Partial<Mp4InspectorProps["defaults"]>) => void;
  onBrowseOutput: (id: string) => void;
  onOpenDir: (dir: string) => void;
  onApplyAll: () => void;
  onOpenSettings: () => void;
  onDownloadFfmpeg: () => void;
  onCancelDownloadFfmpeg: () => void;
}

export function Mp4Inspector({
  item,
  queueCount,
  running,
  defaults,
  ffmpegStatus,
  ffmpegProbing,
  ffmpegDownload,
  onUpdateItem,
  onUpdateDefaults,
  onBrowseOutput,
  onOpenDir,
  onApplyAll,
  onOpenSettings,
  onDownloadFfmpeg,
  onCancelDownloadFfmpeg,
}: Mp4InspectorProps) {
  const activeMode = item ? item.mode : defaults.mode;
  const modeMeta = MP4_MODE_OPTIONS.find((m) => m.value === activeMode) ?? MP4_MODE_OPTIONS[0];
  const badRemuxCodec =
    item && item.mode === "remux_copy" && item.info && !item.info.remux_safe
      ? item.info.info.codec
      : null;

  return (
    <aside className="w-[280px] shrink-0 h-full flex flex-col bg-[var(--workbench-bg)] border-l border-[var(--border)]">
      <div className="h-[35px] shrink-0 px-3 border-b border-[var(--border)] flex items-center justify-between">
        <span className="text-[11px] font-semibold uppercase tracking-[0.04em] text-[var(--muted)]">
          MP4 输出设置
        </span>
        {queueCount > 1 && item && (
          <button
            type="button"
            disabled={running}
            onClick={onApplyAll}
            className="text-[11.5px] text-[var(--primary)] hover:underline disabled:opacity-50 cursor-pointer"
          >
            应用到全部
          </button>
        )}
      </div>

      <div className="flex-1 overflow-y-auto">
        <AccordionSection title="转换模式">
          <div>
            <select
              disabled={running}
              value={activeMode}
              title={modeMeta.detail}
              onChange={(e) => {
                const m = e.target.value as Mp4Mode;
                if (item) onUpdateItem(item.id, { mode: m });
                onUpdateDefaults({ mode: m });
              }}
              className="vsc-input h-[26px] w-full px-2 text-[12px] cursor-pointer"
            >
              {MP4_MODE_OPTIONS.map((m) => (
                <option key={m.value} value={m.value}>
                  {m.label}
                </option>
              ))}
            </select>
            <p
              title={modeMeta.detail}
              className="mt-1.5 text-[11px] text-[var(--muted)] leading-relaxed"
            >
              {modeMeta.hint}
            </p>
          </div>

          {badRemuxCodec && item && (
            <div className="rounded-[4px] bg-[var(--warn-soft)] border border-[var(--warn-accent)]/40 p-2 space-y-1.5">
              <div className="flex items-start gap-1.5 text-[11px] text-[var(--warn)] leading-snug">
                <AlertTriangle className="w-3.5 h-3.5 shrink-0 mt-0.5" />
                <span>编码 {badRemuxCodec} 不适合极速封装，可能无法播放。</span>
              </div>
              <div className="flex items-center gap-1.5">
                <IconButton
                  variant="secondary"
                  onClick={() => {
                    onUpdateItem(item.id, { mode: "visual_lossless" });
                    onUpdateDefaults({ mode: "visual_lossless" });
                  }}
                  className="h-[22px] px-2 text-[11px]"
                >
                  改用视觉无损
                </IconButton>
                <IconButton
                  onClick={() => {
                    onUpdateItem(item.id, { mode: "math_lossless" });
                    onUpdateDefaults({ mode: "math_lossless" });
                  }}
                  className="h-[22px] px-2 text-[11px]"
                >
                  数学无损
                </IconButton>
              </div>
            </div>
          )}

          {activeMode !== "remux_copy" && (
            <div>
              <FieldLabel>编码速度</FieldLabel>
              <SegmentedControl<Mp4Preset>
                size="sm"
                disabled={running}
                options={MP4_PRESET_OPTIONS}
                value={item ? item.preset : defaults.preset}
                onChange={(preset) => {
                  if (item) onUpdateItem(item.id, { preset });
                  onUpdateDefaults({ preset });
                }}
              />
            </div>
          )}
        </AccordionSection>

        <AccordionSection title="输出与选项">
          {item && (
            <div>
              <FieldLabel>输出文件</FieldLabel>
              <div className="flex items-center gap-1">
                <input
                  type="text"
                  disabled={running}
                  value={baseName(item.outputMp4)}
                  title={item.outputMp4}
                  onChange={(e) => {
                    const parent = dirName(item.outputMp4);
                    const nextName = e.target.value.trim();
                    onUpdateItem(item.id, {
                      outputMp4: nextName ? joinDirAndFile(parent, nextName) : "",
                    });
                  }}
                  className="vsc-input h-[26px] flex-1 min-w-0 px-2 text-[12px] selectable"
                />
                <IconButton
                  variant="secondary"
                  disabled={running}
                  onClick={() => onBrowseOutput(item.id)}
                  title="选择 MP4 保存路径"
                  className="w-[26px] h-[26px] shrink-0"
                >
                  <MoreHorizontal className="w-3.5 h-3.5" />
                </IconButton>
              </div>
              {dirName(item.outputMp4) && (
                <button
                  type="button"
                  onClick={() => onOpenDir(dirName(item.outputMp4))}
                  className="mt-1 max-w-full flex items-center gap-1 text-[11px] text-[var(--primary)] hover:underline cursor-pointer"
                >
                  <ExternalLink className="w-3 h-3 shrink-0" />
                  <span className="truncate">{dirName(item.outputMp4)}</span>
                </button>
              )}
            </div>
          )}
          <div className="space-y-1">
            <ToggleRow
              label="保留原文件"
              title="转换完成后保留原 AVI 文件"
              checked={item ? item.keepSourceAvi : defaults.keepSourceAvi}
              disabled={running}
              onChange={(v) => {
                if (item) onUpdateItem(item.id, { keepSourceAvi: v });
                onUpdateDefaults({ keepSourceAvi: v });
              }}
            />
            <ToggleRow
              label="保留音轨"
              title="若源视频包含音频轨则一并保留"
              checked={item ? item.keepAudio : defaults.keepAudio}
              disabled={running}
              onChange={(v) => {
                if (item) onUpdateItem(item.id, { keepAudio: v });
                onUpdateDefaults({ keepAudio: v });
              }}
            />
            <ToggleRow
              label="网络秒开优化"
              title="将 moov atom 移至文件头 (faststart)，便于网页和聊天工具秒开预览"
              checked={item ? item.faststart : defaults.faststart}
              disabled={running}
              onChange={(v) => {
                if (item) onUpdateItem(item.id, { faststart: v });
                onUpdateDefaults({ faststart: v });
              }}
            />
          </div>
        </AccordionSection>

        <AccordionSection title="FFmpeg">
          {ffmpegDownload.active ? (
            <div className="space-y-1.5">
              <div className="flex items-center justify-between gap-2 text-[11.5px]">
                <span className="text-[var(--primary)] truncate">
                  正在下载 {ffmpegDownload.percent.toFixed(0)}%
                </span>
                <button
                  type="button"
                  onClick={onCancelDownloadFfmpeg}
                  className="text-[11px] text-[var(--error)] hover:underline shrink-0 cursor-pointer"
                >
                  取消
                </button>
              </div>
              <div className="h-[4px] w-full rounded-full bg-[var(--surface-hover)] overflow-hidden">
                <div
                  className="h-full bg-[var(--primary)] transition-all duration-150"
                  style={{
                    width: `${Math.min(100, Math.max(2, ffmpegDownload.percent))}%`,
                  }}
                />
              </div>
            </div>
          ) : (
            <div className="space-y-2">
              <div className="flex items-center justify-between gap-2">
                <div className="flex items-center gap-1.5 min-w-0">
                  <StatusDot
                    pulse={ffmpegProbing}
                    tone={ffmpegProbing ? "primary" : ffmpegStatus?.ok ? "success" : "warn"}
                  />
                  <span
                    title={ffmpegStatus?.version ?? ffmpegStatus?.error ?? undefined}
                    className="text-[12px] truncate"
                    style={{
                      color: ffmpegProbing
                        ? "var(--primary)"
                        : ffmpegStatus?.ok
                          ? "var(--success)"
                          : "var(--warn)",
                    }}
                  >
                    {ffmpegProbing
                      ? "正在检测..."
                      : ffmpegStatus?.ok
                        ? "已就绪"
                        : "未安装"}
                  </span>
                </div>
                <button
                  type="button"
                  onClick={onOpenSettings}
                  className="text-[11.5px] text-[var(--primary)] hover:underline shrink-0 cursor-pointer"
                >
                  配置...
                </button>
              </div>
              {!ffmpegProbing && !ffmpegStatus?.ok && (
                <IconButton
                  variant="primary"
                  onClick={onDownloadFfmpeg}
                  className="w-full h-[26px] text-[12px] font-medium"
                >
                  <Download className="w-3.5 h-3.5" />
                  <span>{ffmpegDownload.error ? "重试下载" : "下载 FFmpeg"}</span>
                </IconButton>
              )}
            </div>
          )}
        </AccordionSection>
      </div>
    </aside>
  );
}
