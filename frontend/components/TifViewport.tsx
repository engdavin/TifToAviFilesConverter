import React, { useState } from "react";
import {
  ArrowLeftRight,
  ChevronRight,
  FolderOpen,
  Image as ImageIcon,
  Loader2,
  Maximize2,
  Play,
  PlayCircle,
  X,
  XCircle,
  ZoomIn,
  ZoomOut,
} from "lucide-react";
import logoWatermark from "../assets/logo-watermark.png";
import type { TifQueueItem } from "../types";
import { IconButton } from "./Controls";
import { TimelineDock } from "./TimelineDock";

interface TifViewportProps {
  items: TifQueueItem[];
  item: TifQueueItem | null;
  previewUrl: string | null;
  previewLoading: boolean;
  previewError: string | null;
  frameIndex: number;
  playing: boolean;
  running: boolean;
  onSelectTab: (id: string) => void;
  onCloseTab: (id: string) => void;
  onSelectFolder: () => void;
  onStartExport: () => void;
  onSelectIndex: (idx: number) => void;
  onTogglePlay: () => void;
  onExpand: () => void;
}

function KeyCombo({ keys, sep = "+" }: { keys: string[]; sep?: string }) {
  return (
    <span className="inline-flex items-center shrink-0">
      {keys.map((k, idx) => (
        <React.Fragment key={`${k}-${idx}`}>
          {idx > 0 && <span className="kbd-plus">{sep}</span>}
          <kbd className="kbd">{k}</kbd>
        </React.Fragment>
      ))}
    </span>
  );
}

/** Centered monochrome tonal silhouette watermark derived from the app logo. */
function EmptyWatermark() {
  return (
    <div
      aria-hidden="true"
      className="w-[168px] h-[168px] select-none pointer-events-none bg-[var(--watermark)]"
      style={{
        WebkitMaskImage: `url(${logoWatermark})`,
        maskImage: `url(${logoWatermark})`,
        WebkitMaskRepeat: "no-repeat",
        maskRepeat: "no-repeat",
        WebkitMaskPosition: "center",
        maskPosition: "center",
        WebkitMaskSize: "contain",
        maskSize: "contain",
      }}
    />
  );
}

export function TifViewport({
  items,
  item,
  previewUrl,
  previewLoading,
  previewError,
  frameIndex,
  playing,
  running,
  onSelectTab,
  onCloseTab,
  onSelectFolder,
  onStartExport,
  onSelectIndex,
  onTogglePlay,
  onExpand,
}: TifViewportProps) {
  const [fit, setFit] = useState(true);
  const [zoom, setZoom] = useState(1);
  const [pan, setPan] = useState({ x: 0, y: 0 });
  const [dragOrigin, setDragOrigin] = useState<{ x: number; y: number } | null>(null);

  const resetView = () => {
    setFit(true);
    setZoom(1);
    setPan({ x: 0, y: 0 });
  };

  const handleWheel = (e: React.WheelEvent<HTMLDivElement>) => {
    if (!previewUrl) return;
    e.preventDefault();
    const factor = e.deltaY < 0 ? 1.18 : 1 / 1.18;
    const next = Math.min(8, Math.max(0.15, (fit ? 1 : zoom) * factor));
    setFit(false);
    setZoom(next);
  };

  const handlePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (fit || !previewUrl) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    setDragOrigin({ x: e.clientX - pan.x, y: e.clientY - pan.y });
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!dragOrigin) return;
    setPan({ x: e.clientX - dragOrigin.x, y: e.clientY - dragOrigin.y });
  };

  const handlePointerUp = () => {
    setDragOrigin(null);
  };

  const curFrameName = item?.scan?.frames[frameIndex]?.filename;

  const emptyRows: Array<{
    icon: React.ReactNode;
    label: string;
    keys: string[];
    sep?: string;
    onClick?: () => void;
  }> = [
    {
      icon: <FolderOpen className="w-[15px] h-[15px]" strokeWidth={1.6} />,
      label: "打开 TIF 文件夹",
      keys: ["Ctrl", "O"],
      onClick: onSelectFolder,
    },
    {
      icon: <Play className="w-[15px] h-[15px]" strokeWidth={1.6} />,
      label: "开始导出 AVI / MP4",
      keys: ["Ctrl", "Enter"],
      onClick: onStartExport,
    },
    {
      icon: <PlayCircle className="w-[15px] h-[15px]" strokeWidth={1.6} />,
      label: "播放 / 暂停预览",
      keys: ["Space"],
    },
    {
      icon: <ArrowLeftRight className="w-[15px] h-[15px]" strokeWidth={1.6} />,
      label: "逐帧切换预览",
      keys: ["←", "→"],
      sep: "/",
    },
    {
      icon: <XCircle className="w-[15px] h-[15px]" strokeWidth={1.6} />,
      label: "取消 / 关闭",
      keys: ["Esc"],
    },
  ];

  return (
    <main className="flex-1 min-w-0 h-full flex flex-col bg-[var(--editor-bg)]">
      {/* VS Code Editor Tab Bar */}
      {items.length > 0 && (
        <div className="h-[35px] shrink-0 bg-[var(--workbench-bg)] border-b border-[var(--border)] flex items-stretch justify-between">
          <div className="flex items-stretch overflow-x-auto min-w-0">
            {items.map((tab) => {
              const active = tab.id === item?.id;
              return (
                <div
                  key={tab.id}
                  onClick={() => onSelectTab(tab.id)}
                  title={tab.folderPath}
                  className={`group relative h-full px-3 flex items-center gap-1.5 border-r border-[var(--border)] shrink-0 cursor-pointer transition-colors max-w-[190px] ${
                    active
                      ? "bg-[var(--editor-bg)] text-[var(--text)]"
                      : "bg-[var(--workbench-bg)] text-[var(--muted)] hover:bg-[var(--surface-subtle)] hover:text-[var(--text)]"
                  }`}
                >
                  {active && (
                    <span className="absolute inset-x-0 top-0 h-[2px] bg-[var(--primary)]" />
                  )}
                  <ImageIcon
                    className={`w-3.5 h-3.5 shrink-0 ${
                      active ? "text-[var(--primary)]" : "text-[var(--muted)]"
                    }`}
                  />
                  <span className="text-[12px] truncate">{tab.folderName}</span>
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

          {/* Right editor actions (zoom controls) */}
          {previewUrl && (
            <div className="flex items-center gap-0.5 px-2 shrink-0 border-l border-[var(--border)] bg-[var(--workbench-bg)]">
              {previewLoading && (
                <Loader2 className="w-3.5 h-3.5 text-[var(--primary)] animate-spin mr-1" />
              )}
              <IconButton
                title="缩小"
                onClick={() => {
                  const next = Math.max(0.15, (fit ? 1 : zoom) / 1.25);
                  setFit(false);
                  setZoom(next);
                }}
                className="w-[24px] h-[24px]"
              >
                <ZoomOut className="w-3.5 h-3.5" />
              </IconButton>
              <button
                type="button"
                onClick={() =>
                  fit ? (setFit(false), setZoom(1), setPan({ x: 0, y: 0 })) : resetView()
                }
                title="切换适应窗口 / 100% 原始尺寸"
                className="h-[24px] px-1.5 rounded-[4px] font-mono-num text-[11px] text-[var(--text-secondary)] hover:bg-[var(--surface-hover)] cursor-pointer"
              >
                {fit ? "适应" : `${Math.round(zoom * 100)}%`}
              </button>
              <IconButton
                title="放大"
                onClick={() => {
                  const next = Math.min(8, (fit ? 1 : zoom) * 1.25);
                  setFit(false);
                  setZoom(next);
                }}
                className="w-[24px] h-[24px]"
              >
                <ZoomIn className="w-3.5 h-3.5" />
              </IconButton>
              <IconButton title="全屏放大预览" onClick={onExpand} className="w-[24px] h-[24px]">
                <Maximize2 className="w-3.5 h-3.5" />
              </IconButton>
            </div>
          )}
        </div>
      )}

      {/* VS Code Breadcrumbs Bar */}
      {item && (
        <div className="h-[24px] shrink-0 px-3 bg-[var(--editor-bg)] border-b border-[var(--border-subtle)] flex items-center justify-between gap-3 text-[11.5px] text-[var(--muted)]">
          <div className="flex items-center gap-1 min-w-0 truncate">
            <span className="truncate">{item.folderName}</span>
            {curFrameName && (
              <>
                <ChevronRight className="w-3 h-3 shrink-0 opacity-70" />
                <span className="font-mono-num text-[var(--text-secondary)] truncate">
                  {curFrameName}
                </span>
              </>
            )}
          </div>
          {item.scan && (
            <span className="font-mono-num shrink-0 whitespace-nowrap">
              {item.scan.width} × {item.scan.height} · {item.scan.frames.length} 帧
            </span>
          )}
        </div>
      )}

      {/* Pure White Editor Canvas */}
      <div
        onWheel={handleWheel}
        onDoubleClick={() => {
          if (!previewUrl) return;
          if (fit) {
            setFit(false);
            setZoom(1);
            setPan({ x: 0, y: 0 });
          } else {
            resetView();
          }
        }}
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        onPointerLeave={handlePointerUp}
        className={`relative flex-1 min-h-0 flex items-center justify-center overflow-hidden p-5 bg-[var(--editor-bg)] ${
          previewUrl && !fit ? (dragOrigin ? "cursor-grabbing" : "cursor-grab") : ""
        }`}
      >
        {!item ? (
          /* Minimalist VS Code Empty Canvas (watermark + 5 shortcut rows) */
          <div className="flex flex-col items-center justify-center -mt-4">
            <EmptyWatermark />
            <div className="mt-8 w-[332px] space-y-0.5">
              {emptyRows.map((row) => {
                const content = (
                  <>
                    <span className="flex items-center gap-2.5 min-w-0">
                      <span className="text-[var(--muted)] flex items-center shrink-0">
                        {row.icon}
                      </span>
                      <span className="truncate">{row.label}</span>
                    </span>
                    <KeyCombo keys={row.keys} sep={row.sep} />
                  </>
                );
                return row.onClick ? (
                  <button
                    key={row.label}
                    type="button"
                    onClick={row.onClick}
                    className="w-full h-[31px] px-2 rounded-[4px] flex items-center justify-between gap-4 text-[13px] text-[var(--text-secondary)] hover:bg-[var(--surface-subtle)] hover:text-[var(--text)] transition-colors cursor-pointer"
                  >
                    {content}
                  </button>
                ) : (
                  <div
                    key={row.label}
                    className="w-full h-[31px] px-2 rounded-[4px] flex items-center justify-between gap-4 text-[13px] text-[var(--muted)]"
                  >
                    {content}
                  </div>
                );
              })}
            </div>
          </div>
        ) : item.scanning ? (
          <div className="flex items-center gap-2.5 text-[var(--text-secondary)]">
            <Loader2 className="w-4 h-4 text-[var(--primary)] animate-spin" />
            <span className="text-[13px]">正在扫描 {item.folderName} ...</span>
          </div>
        ) : previewUrl ? (
          <div
            className="checkerboard-light border border-[var(--input-border)] shadow-sm transition-transform duration-75"
            style={
              fit
                ? { maxWidth: "100%", maxHeight: "100%" }
                : {
                    transform: `translate(${pan.x}px, ${pan.y}px) scale(${zoom})`,
                    transformOrigin: "center center",
                  }
            }
          >
            <img
              src={previewUrl}
              alt={curFrameName ?? "preview"}
              draggable={false}
              className={
                fit
                  ? "block max-w-full max-h-[calc(100vh-225px)] object-contain"
                  : "block object-contain"
              }
            />
          </div>
        ) : (
          <div className="flex items-center gap-2 text-[var(--muted)] text-[13px] px-6 text-center">
            {previewLoading ? (
              <>
                <Loader2 className="w-4 h-4 text-[var(--primary)] animate-spin" />
                <span>正在加载首帧预览...</span>
              </>
            ) : (
              <span>{previewError || item.scanError || "暂无可预览图像"}</span>
            )}
          </div>
        )}
      </div>

      {/* Light Modern Timeline Dock */}
      {item?.scan && item.scan.frames.length > 0 && (
        <TimelineDock
          scan={item.scan}
          currentIndex={frameIndex}
          playing={playing}
          disabled={item.scanning}
          onSelectIndex={onSelectIndex}
          onTogglePlay={onTogglePlay}
          onExpand={onExpand}
        />
      )}
    </main>
  );
}
