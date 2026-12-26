import React, { useRef, useState } from "react";
import { ChevronLeft, ChevronRight, Maximize2, Pause, Play } from "lucide-react";
import type { ScanResultDto } from "../types";
import { IconButton } from "./Controls";

interface TimelineDockProps {
  scan: ScanResultDto;
  currentIndex: number;
  playing: boolean;
  disabled?: boolean;
  showExpand?: boolean;
  darkSurface?: boolean;
  onSelectIndex: (idx: number) => void;
  onTogglePlay: () => void;
  onExpand?: () => void;
}

export function TimelineDock({
  scan,
  currentIndex,
  playing,
  disabled,
  showExpand = true,
  darkSurface = false,
  onSelectIndex,
  onTogglePlay,
  onExpand,
}: TimelineDockProps) {
  const trackRef = useRef<HTMLDivElement>(null);
  const draggingRef = useRef(false);
  const [hoverInfo, setHoverInfo] = useState<{
    xPct: number;
    label: string;
    isGap: boolean;
  } | null>(null);

  const total = scan.frames.length;
  const clampedIdx = Math.min(Math.max(0, currentIndex), Math.max(0, total - 1));
  const currentFrame = scan.frames[clampedIdx];
  const frac = total > 1 ? clampedIdx / (total - 1) : 0;
  const canStep = total > 1 && !disabled;

  const clientXToFrac = (clientX: number) => {
    const el = trackRef.current;
    if (!el) return 0;
    const rect = el.getBoundingClientRect();
    if (rect.width <= 0) return 0;
    return Math.min(1, Math.max(0, (clientX - rect.left) / rect.width));
  };

  const scrubToClientX = (clientX: number) => {
    if (!canStep) return;
    const t = clientXToFrac(clientX);
    const next = Math.round(t * (total - 1));
    if (next !== clampedIdx) {
      onSelectIndex(next);
    }
  };

  const updateHover = (clientX: number) => {
    const el = trackRef.current;
    if (!el || total === 0) return;
    const rect = el.getBoundingClientRect();
    const t = clientXToFrac(clientX);
    const nearGap = scan.missing_gaps.find(
      (g) => Math.abs((g.pos - t) * rect.width) <= 6,
    );
    if (nearGap) {
      setHoverInfo({
        xPct: Math.min(92, Math.max(8, t * 100)),
        label: `▲ 跳号：缺失 ${nearGap.missing} 帧（索引 ${nearGap.prev_index} ~ ${nearGap.next_index}）`,
        isGap: true,
      });
    } else {
      const hIdx = Math.min(total - 1, Math.round(t * (total - 1)));
      const hName = scan.frames[hIdx]?.filename ?? "";
      setHoverInfo({
        xPct: Math.min(92, Math.max(8, t * 100)),
        label: `第 ${hIdx + 1} / ${total} 帧 · ${hName}`,
        isGap: false,
      });
    }
  };

  const handlePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!canStep) return;
    draggingRef.current = true;
    e.currentTarget.setPointerCapture(e.pointerId);
    scrubToClientX(e.clientX);
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    updateHover(e.clientX);
    if (draggingRef.current) {
      scrubToClientX(e.clientX);
    }
  };

  const handlePointerUp = (e: React.PointerEvent<HTMLDivElement>) => {
    if (draggingRef.current) {
      draggingRef.current = false;
      e.currentTarget.releasePointerCapture(e.pointerId);
    }
  };

  const btnVariant = darkSurface ? "dark" : "ghost";

  return (
    <div
      className={
        darkSurface
          ? "shrink-0 bg-[#181818] border-t border-[#2b2b2b] px-3 py-2 text-[#cccccc]"
          : "shrink-0 bg-[var(--timeline-bg)] border-t border-[var(--border)] px-3 py-2 text-[var(--text)]"
      }
    >
      <div className="flex items-center gap-1">
        <IconButton
          variant={btnVariant}
          active={playing}
          disabled={!canStep}
          onClick={onTogglePlay}
          title={playing ? "暂停预览 (Space)" : "播放预览 (Space)"}
          className="w-[26px] h-[26px] shrink-0"
        >
          {playing ? <Pause className="w-3.5 h-3.5" /> : <Play className="w-3.5 h-3.5 ml-0.5" />}
        </IconButton>

        <IconButton
          variant={btnVariant}
          disabled={!canStep || clampedIdx <= 0}
          onClick={() => onSelectIndex(clampedIdx - 1)}
          title="上一帧 (←)"
          className="w-[24px] h-[26px] shrink-0"
        >
          <ChevronLeft className="w-3.5 h-3.5" />
        </IconButton>

        <IconButton
          variant={btnVariant}
          disabled={!canStep || clampedIdx + 1 >= total}
          onClick={() => onSelectIndex(clampedIdx + 1)}
          title="下一帧 (→)"
          className="w-[24px] h-[26px] shrink-0"
        >
          <ChevronRight className="w-3.5 h-3.5" />
        </IconButton>

        {/* Interactive Scrubbing Track */}
        <div
          ref={trackRef}
          onPointerDown={handlePointerDown}
          onPointerMove={handlePointerMove}
          onPointerUp={handlePointerUp}
          onPointerLeave={() => {
            if (!draggingRef.current) setHoverInfo(null);
          }}
          className={`relative flex-1 h-[24px] mx-1.5 rounded-[4px] border overflow-visible select-none ${
            darkSurface
              ? "bg-[#1f1f1f] border-[#3c3c3c]"
              : "bg-[var(--timeline-track)] border-[var(--timeline-border)]"
          } ${canStep ? "cursor-pointer" : "cursor-default opacity-55"}`}
        >
          {/* Floating hover tooltip */}
          {hoverInfo && (
            <div
              className={`pointer-events-none absolute -top-7 -translate-x-1/2 z-20 px-2 h-[22px] rounded-[4px] flex items-center whitespace-nowrap font-mono-num text-[11px] border ${
                hoverInfo.isGap
                  ? darkSurface
                    ? "bg-[#2a210f] border-amber-500/70 text-amber-300"
                    : "bg-[#fffbeb] border-amber-400 text-[#92400e]"
                  : darkSurface
                    ? "bg-[#252526] border-[#454545] text-[#e0e0e0]"
                    : "bg-[var(--tooltip-bg)] border-[var(--tooltip-border)] text-[var(--text)]"
              }`}
              style={{
                left: `${hoverInfo.xPct}%`,
                boxShadow: "var(--tooltip-shadow)",
              }}
            >
              {hoverInfo.label}
            </div>
          )}

          {/* Track inner surface */}
          <div className="absolute inset-0 rounded-[3px] overflow-hidden">
            {/* Micro ticks */}
            <div className="absolute inset-x-0 top-0 h-1.5 flex justify-between px-2 pointer-events-none opacity-45">
              {Array.from({ length: 24 }).map((_, i) => (
                <span
                  key={i}
                  className={darkSurface ? "w-px bg-[#555555]" : "w-px bg-[var(--muted)]/55"}
                  style={{ height: i % 4 === 0 ? "5px" : "2.5px" }}
                />
              ))}
            </div>

            {/* Active progress fill */}
            <div
              className="absolute inset-y-0 left-0 transition-[width] duration-75"
              style={{
                width: `${frac * 100}%`,
                backgroundColor: darkSurface ? "rgba(0,120,212,0.28)" : "rgba(0,95,184,0.14)",
              }}
            />

            {/* Missing-frame amber gap markers */}
            {scan.missing_gaps.map((g, i) => (
              <div
                key={i}
                className="absolute top-[2px] bottom-[2px] w-[3px] -translate-x-1/2 rounded-[1px]"
                style={{
                  left: `${g.pos * 100}%`,
                  backgroundColor: darkSurface ? "#d7ba7d" : "#d97706",
                }}
              />
            ))}
          </div>

          {/* Playhead line & knob */}
          <div
            className="pointer-events-none absolute top-0 bottom-0 w-[2px] -translate-x-1/2"
            style={{
              left: `${frac * 100}%`,
              backgroundColor: darkSurface ? "#0078d4" : "var(--primary)",
            }}
          >
            <div
              className="absolute top-1/2 left-1/2 -translate-x-1/2 -translate-y-1/2 w-[10px] h-[10px] rounded-full bg-white border-2 shadow-xs"
              style={{
                borderColor: darkSurface ? "#0078d4" : "var(--primary)",
              }}
            />
          </div>
        </div>

        <span
          className={`font-mono-num text-[11px] min-w-[60px] text-right shrink-0 ${
            darkSurface ? "text-[#b5b5b5]" : "text-[var(--text-secondary)]"
          }`}
        >
          {total > 0 ? `${clampedIdx + 1} / ${total}` : "0 / 0"}
        </span>

        {showExpand && (
          <IconButton
            variant={btnVariant}
            disabled={!currentFrame}
            onClick={onExpand}
            title="全屏放大预览"
            className="w-[26px] h-[26px] shrink-0"
          >
            <Maximize2 className="w-3.5 h-3.5" />
          </IconButton>
        )}
      </div>

      <div className="mt-1 flex items-center justify-between gap-3 text-[11px]">
        <span
          className={`font-mono-num truncate ${
            darkSurface ? "text-[#8b8b8b]" : "text-[var(--muted)]"
          }`}
        >
          {currentFrame?.filename ?? "--"} · 索引 {scan.start_index} ~ {scan.end_index}
        </span>
        {scan.missing_indices_count > 0 ? (
          <span
            title="橙色刻度表示缺失的帧索引"
            className="whitespace-nowrap shrink-0 font-medium"
            style={{ color: darkSurface ? "#d7ba7d" : "var(--warn)" }}
          >
            ▲ 跳号 {scan.missing_indices_count} 帧
          </span>
        ) : (
          <span
            className="whitespace-nowrap shrink-0"
            style={{ color: darkSurface ? "#3fb950" : "var(--success)" }}
          >
            ● 序列连续
          </span>
        )}
      </div>
    </div>
  );
}
