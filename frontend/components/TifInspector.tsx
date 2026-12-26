import { AlertTriangle, ChevronDown, ExternalLink, MoreHorizontal, RefreshCw } from "lucide-react";
import {
  ALL_PREFIX_LABEL,
  ALL_PREFIX_TOKEN,
  baseName,
  CODEC_OPTIONS,
  dirName,
  isCodecRemuxSafe,
  joinDirAndFile,
  MP4_MODE_OPTIONS,
  parseFps,
  type FfmpegDownloadState,
  type FfmpegProbeDto,
  type Mp4Mode,
  type Mp4Preset,
  type TifQueueItem,
} from "../types";
import {
  AccordionSection,
  Badge,
  FieldLabel,
  IconButton,
  SegmentedControl,
  ToggleRow,
} from "./Controls";

interface TifInspectorProps {
  item: TifQueueItem | null;
  queueCount: number;
  running: boolean;
  defaults: {
    fpsText: string;
    codec: string;
    resizeToFirst: boolean;
    verifyOutput: boolean;
    alsoExportMp4: boolean;
    mp4Mode: Mp4Mode;
    mp4Preset: Mp4Preset;
  };
  ffmpegStatus: FfmpegProbeDto | null;
  ffmpegDownload: FfmpegDownloadState;
  onUpdateItem: (id: string, patch: Partial<TifQueueItem>) => void;
  onUpdateDefaults: (patch: Partial<TifInspectorProps["defaults"]>) => void;
  onRescanItem: (id: string, prefixOverride?: string) => void;
  onBrowseOutput: (id: string) => void;
  onOpenDir: (dir: string) => void;
  onApplyAll: () => void;
  onOpenSettings: () => void;
  onDownloadFfmpeg: () => void;
  onCancelDownloadFfmpeg: () => void;
}

const FPS_PRESETS = [
  { value: "15", label: "15" },
  { value: "24", label: "24" },
  { value: "30", label: "30" },
  { value: "60", label: "60" },
] as const;

export function TifInspector({
  item,
  queueCount,
  running,
  defaults,
  ffmpegStatus,
  ffmpegDownload,
  onUpdateItem,
  onUpdateDefaults,
  onRescanItem,
  onBrowseOutput,
  onOpenDir,
  onApplyAll,
  onOpenSettings,
  onDownloadFfmpeg,
  onCancelDownloadFfmpeg,
}: TifInspectorProps) {
  const fpsVal = item ? item.fpsText : defaults.fpsText;
  const fpsCheck = parseFps(fpsVal);
  const currentCodec = item ? item.codec : defaults.codec;
  const currentAlsoMp4 = item ? item.alsoExportMp4 : defaults.alsoExportMp4;
  const currentMp4Mode = item ? item.mp4Mode : defaults.mp4Mode;

  const remuxRisk =
    currentAlsoMp4 && currentMp4Mode === "remux_copy" && !isCodecRemuxSafe(currentCodec);

  return (
    <aside className="w-[280px] shrink-0 h-full flex flex-col bg-[var(--workbench-bg)] border-l border-[var(--border)]">
      {/* Right sidebar header */}
      <div className="h-[35px] shrink-0 px-3 border-b border-[var(--border)] flex items-center justify-between">
        <span className="text-[11px] font-semibold uppercase tracking-[0.04em] text-[var(--muted)]">
          输出设置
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
        {item ? (
          <>
            <AccordionSection title="序列匹配">
              <div>
                <FieldLabel>文件前缀</FieldLabel>
                <div className="flex items-center gap-1">
                  <input
                    type="text"
                    disabled={running}
                    value={item.prefix === ALL_PREFIX_TOKEN ? "" : item.prefix}
                    placeholder="自动识别"
                    onChange={(e) => onUpdateItem(item.id, { prefix: e.target.value })}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") onRescanItem(item.id);
                    }}
                    className="vsc-input h-[26px] flex-1 min-w-0 px-2 text-[12px]"
                  />
                  <div className="relative shrink-0">
                    <select
                      disabled={running}
                      title="选择自动识别的前缀"
                      value=""
                      onChange={(e) => {
                        if (e.target.value) {
                          onUpdateItem(item.id, { prefix: e.target.value });
                          onRescanItem(item.id, e.target.value);
                        }
                      }}
                      className="h-[26px] w-[24px] opacity-0 absolute inset-0 cursor-pointer"
                    >
                      <option value="">选择前缀</option>
                      {item.scan?.detected_prefixes.map(([p, cnt]) => (
                        <option key={p} value={p}>
                          {p}（{cnt} 帧）
                        </option>
                      ))}
                      <option value={ALL_PREFIX_TOKEN}>{ALL_PREFIX_LABEL}</option>
                    </select>
                    <div className="w-[24px] h-[26px] rounded-[4px] bg-[var(--input-bg)] border border-[var(--input-border)] flex items-center justify-center text-[var(--muted)] pointer-events-none">
                      <ChevronDown className="w-3.5 h-3.5" />
                    </div>
                  </div>
                  <IconButton
                    variant="secondary"
                    disabled={running || item.scanning}
                    onClick={() => onRescanItem(item.id)}
                    title="重新扫描当前序列"
                    className="w-[26px] h-[26px] shrink-0"
                  >
                    <RefreshCw className={`w-3 h-3 ${item.scanning ? "animate-spin" : ""}`} />
                  </IconButton>
                </div>
              </div>
            </AccordionSection>

            <AccordionSection title="编码与帧率">
              <div className="flex items-center justify-between gap-2">
                <span className="text-[12px] text-[var(--text-secondary)]">帧率 (FPS)</span>
                <input
                  type="text"
                  disabled={running}
                  value={item.fpsText}
                  onChange={(e) => {
                    onUpdateItem(item.id, { fpsText: e.target.value });
                    onUpdateDefaults({ fpsText: e.target.value });
                  }}
                  className={`vsc-input h-[24px] w-[64px] px-2 text-center font-mono-num text-[12px] ${
                    fpsCheck.error ? "vsc-input-error" : ""
                  }`}
                />
              </div>
              {fpsCheck.error && (
                <p className="text-[11px] text-[var(--error)] -mt-1">{fpsCheck.error}</p>
              )}
              <SegmentedControl
                size="sm"
                disabled={running}
                options={FPS_PRESETS}
                value={item.fpsText.trim() as "15" | "24" | "30" | "60"}
                onChange={(val) => {
                  onUpdateItem(item.id, { fpsText: val });
                  onUpdateDefaults({ fpsText: val });
                }}
              />
              <div>
                <FieldLabel>视频编码</FieldLabel>
                <select
                  disabled={running}
                  value={item.codec}
                  title="AUTO 自动按 MJPG → DIVX → IYUV → XVID 回退"
                  onChange={(e) => {
                    onUpdateItem(item.id, { codec: e.target.value });
                    onUpdateDefaults({ codec: e.target.value });
                  }}
                  className="vsc-input h-[26px] w-full px-2 text-[12px] cursor-pointer"
                >
                  {CODEC_OPTIONS.map((opt) => (
                    <option key={opt.value} value={opt.value}>
                      {opt.label}
                    </option>
                  ))}
                </select>
              </div>
            </AccordionSection>

            <AccordionSection title="输出与校验">
              <div>
                <FieldLabel>输出文件</FieldLabel>
                <div className="flex items-center gap-1">
                  <input
                    type="text"
                    disabled={running}
                    value={baseName(item.outputVideo)}
                    title={item.outputVideo}
                    onChange={(e) => {
                      const parent = dirName(item.outputVideo);
                      const nextName = e.target.value.trim();
                      onUpdateItem(item.id, {
                        outputVideo: nextName ? joinDirAndFile(parent, nextName) : "",
                      });
                    }}
                    className="vsc-input h-[26px] flex-1 min-w-0 px-2 text-[12px] selectable"
                  />
                  <IconButton
                    variant="secondary"
                    disabled={running}
                    onClick={() => onBrowseOutput(item.id)}
                    title="选择输出路径"
                    className="w-[26px] h-[26px] shrink-0"
                  >
                    <MoreHorizontal className="w-3.5 h-3.5" />
                  </IconButton>
                </div>
                {dirName(item.outputVideo) && (
                  <button
                    type="button"
                    onClick={() => onOpenDir(dirName(item.outputVideo))}
                    title={`打开目录：${dirName(item.outputVideo)}`}
                    className="mt-1 max-w-full flex items-center gap-1 text-[11px] text-[var(--primary)] hover:underline cursor-pointer"
                  >
                    <ExternalLink className="w-3 h-3 shrink-0" />
                    <span className="truncate">{dirName(item.outputVideo)}</span>
                  </button>
                )}
              </div>

              <div className="pt-1 border-t border-[var(--border-subtle)] space-y-1">
                <ToggleRow
                  label="自动缩放"
                  title="尺寸不一致时自动缩放到首帧尺寸"
                  checked={item.resizeToFirst}
                  disabled={running}
                  onChange={(v) => {
                    onUpdateItem(item.id, { resizeToFirst: v });
                    onUpdateDefaults({ resizeToFirst: v });
                  }}
                />
                <ToggleRow
                  label="校验输出"
                  title="转换完成后校验视频帧数与完整性"
                  checked={item.verifyOutput}
                  disabled={running}
                  onChange={(v) => {
                    onUpdateItem(item.id, { verifyOutput: v });
                    onUpdateDefaults({ verifyOutput: v });
                  }}
                />
                <ToggleRow
                  label="同时生成 MP4"
                  checked={item.alsoExportMp4}
                  disabled={running}
                  title="生成 AVI 后自动调用 FFmpeg 输出同目录同名 .mp4 文件（保留原 AVI）"
                  onChange={(v) => {
                    onUpdateItem(item.id, { alsoExportMp4: v });
                    onUpdateDefaults({ alsoExportMp4: v });
                  }}
                />
              </div>

              {item.alsoExportMp4 && (
                <div className="pl-2.5 border-l-2 border-[var(--primary)]/50 space-y-1.5">
                  <FieldLabel>MP4 模式</FieldLabel>
                  <select
                    disabled={running}
                    value={item.mp4Mode}
                    onChange={(e) => {
                      const mode = e.target.value as Mp4Mode;
                      onUpdateItem(item.id, { mp4Mode: mode });
                      onUpdateDefaults({ mp4Mode: mode });
                    }}
                    className="vsc-input h-[26px] w-full px-2 text-[12px] cursor-pointer"
                  >
                    {MP4_MODE_OPTIONS.map((m) => (
                      <option key={m.value} value={m.value}>
                        {m.label}
                      </option>
                    ))}
                  </select>
                  {remuxRisk && (
                    <div className="flex items-start gap-1 text-[10.5px] text-[var(--warn)] leading-snug">
                      <AlertTriangle className="w-3 h-3 shrink-0 mt-0.5" />
                      <span>当前编码不支持极速封装，建议改用视觉无损。</span>
                    </div>
                  )}
                  {ffmpegDownload.active ? (
                    <div className="space-y-1">
                      <div className="flex items-center justify-between gap-2 text-[10.5px]">
                        <span className="text-[var(--primary)] truncate">
                          正在下载 FFmpeg {ffmpegDownload.percent.toFixed(0)}%
                        </span>
                        <button
                          type="button"
                          onClick={onCancelDownloadFfmpeg}
                          className="text-[var(--error)] hover:underline shrink-0 cursor-pointer"
                        >
                          取消
                        </button>
                      </div>
                      <div className="h-[3px] w-full rounded-full bg-[var(--surface-hover)] overflow-hidden">
                        <div
                          className="h-full bg-[var(--primary)] transition-all duration-150"
                          style={{
                            width: `${Math.min(100, Math.max(2, ffmpegDownload.percent))}%`,
                          }}
                        />
                      </div>
                    </div>
                  ) : (
                    ffmpegStatus &&
                    !ffmpegStatus.ok && (
                      <div className="flex items-center justify-between gap-2 text-[10.5px] text-[var(--warn)]">
                        <span className="truncate">未安装 FFmpeg</span>
                        <span className="flex items-center gap-2 shrink-0">
                          <button
                            type="button"
                            onClick={onDownloadFfmpeg}
                            className="text-[var(--primary)] font-medium hover:underline cursor-pointer"
                          >
                            下载
                          </button>
                          <button
                            type="button"
                            onClick={onOpenSettings}
                            className="text-[var(--muted)] hover:text-[var(--text)] hover:underline cursor-pointer"
                          >
                            设置
                          </button>
                        </span>
                      </div>
                    )
                  )}
                </div>
              )}
            </AccordionSection>

            {item.scan && (
              <AccordionSection
                title="序列信息"
                right={
                  item.scan.missing_indices_count > 0 ? (
                    <Badge tone="warn">跳号 {item.scan.missing_indices_count}</Badge>
                  ) : undefined
                }
              >
                <div className="grid grid-cols-2 gap-1.5">
                  {[
                    { k: "总帧数", v: `${item.scan.frames.length} 帧` },
                    { k: "分辨率", v: `${item.scan.width}×${item.scan.height}` },
                    {
                      k: "预计时长",
                      v: fpsCheck.value
                        ? `${(item.scan.frames.length / fpsCheck.value).toFixed(2)} s`
                        : "--",
                    },
                    { k: "索引范围", v: `${item.scan.start_index} ~ ${item.scan.end_index}` },
                  ].map((m) => (
                    <div
                      key={m.k}
                      className="rounded-[3px] bg-[var(--editor-bg)] border border-[var(--border)] px-2 py-1.5"
                    >
                      <span className="text-[10.5px] text-[var(--muted)]">{m.k}</span>
                      <p className="font-mono-num text-[12px] font-semibold text-[var(--text)] truncate">
                        {m.v}
                      </p>
                    </div>
                  ))}
                </div>
              </AccordionSection>
            )}
          </>
        ) : (
          <AccordionSection title="默认导出参数">
            <div className="flex items-center justify-between gap-2">
              <span className="text-[12px] text-[var(--text-secondary)]">帧率 (FPS)</span>
              <input
                type="text"
                value={defaults.fpsText}
                onChange={(e) => onUpdateDefaults({ fpsText: e.target.value })}
                className={`vsc-input h-[24px] w-[64px] px-2 text-center font-mono-num text-[12px] ${
                  fpsCheck.error ? "vsc-input-error" : ""
                }`}
              />
            </div>
            <SegmentedControl
              size="sm"
              options={FPS_PRESETS}
              value={defaults.fpsText.trim() as "15" | "24" | "30" | "60"}
              onChange={(val) => onUpdateDefaults({ fpsText: val })}
            />
            <div>
              <FieldLabel>视频编码</FieldLabel>
              <select
                value={defaults.codec}
                title="AUTO 自动按 MJPG → DIVX → IYUV → XVID 回退"
                onChange={(e) => onUpdateDefaults({ codec: e.target.value })}
                className="vsc-input h-[26px] w-full px-2 text-[12px] cursor-pointer"
              >
                {CODEC_OPTIONS.map((opt) => (
                  <option key={opt.value} value={opt.value}>
                    {opt.label}
                  </option>
                ))}
              </select>
            </div>
            <div className="pt-1 border-t border-[var(--border-subtle)] space-y-1">
              <ToggleRow
                label="自动缩放"
                title="尺寸不一致时自动缩放到首帧尺寸"
                checked={defaults.resizeToFirst}
                onChange={(v) => onUpdateDefaults({ resizeToFirst: v })}
              />
              <ToggleRow
                label="校验输出"
                title="转换完成后校验视频帧数与完整性"
                checked={defaults.verifyOutput}
                onChange={(v) => onUpdateDefaults({ verifyOutput: v })}
              />
              <ToggleRow
                label="同时生成 MP4"
                title="生成 AVI 后自动调用 FFmpeg 输出同目录同名 .mp4 文件（保留原 AVI）"
                checked={defaults.alsoExportMp4}
                onChange={(v) => onUpdateDefaults({ alsoExportMp4: v })}
              />
            </div>
            {defaults.alsoExportMp4 && (
              <div className="pl-2.5 border-l-2 border-[var(--primary)]/50">
                <FieldLabel>MP4 模式</FieldLabel>
                <select
                  value={defaults.mp4Mode}
                  onChange={(e) => onUpdateDefaults({ mp4Mode: e.target.value as Mp4Mode })}
                  className="vsc-input h-[26px] w-full px-2 text-[12px] cursor-pointer"
                >
                  {MP4_MODE_OPTIONS.map((m) => (
                    <option key={m.value} value={m.value}>
                      {m.label}
                    </option>
                  ))}
                </select>
              </div>
            )}
          </AccordionSection>
        )}
      </div>
    </aside>
  );
}
