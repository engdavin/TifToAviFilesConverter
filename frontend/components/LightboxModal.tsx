import React, { useState } from "react";
import { Maximize, X, ZoomIn, ZoomOut } from "lucide-react";
import type { TifQueueItem } from "../types";
import { IconButton } from "./Controls";
import { TimelineDock } from "./TimelineDock";

interface LightboxModalProps {
  open: boolean;
  item: TifQueueItem | null;
  previewUrl: string | null;
  frameIndex: number;
  playing: boolean;
  onClose: () => void;
  onSelectIndex: (idx: number) => void;
  onTogglePlay: () => void;
}

export function LightboxModal({
  open,
  item,
  previewUrl,
  frameIndex,
  playing,
  onClose,
  onSelectIndex,
  onTogglePlay,
}: LightboxModalProps) {
  const [fit, setFit] = useState(true);
  const [zoom, setZoom] = useState(1);
  const [pan, setPan] = useState({ x: 0, y: 0 });
  const [dragOrigin, setDragOrigin] = useState<{ x: number; y: number } | null>(null);

  if (!open || !item) return null;
  const frameName = item.scan?.frames[frameIndex]?.filename ?? "放大预览";

  const handleWheel = (e: React.WheelEvent<HTMLDivElement>) => {
    if (!previewUrl) return;
    e.preventDefault();
    const factor = e.deltaY < 0 ? 1.18 : 1 / 1.18;
    const next = Math.min(8, Math.max(0.15, (fit ? 1 : zoom) * factor));
    setFit(false);
    setZoom(next);
  };

  return (
    <div
      onClick={onClose}
      className="fixed inset-0 z-50 bg-black/75 flex items-center justify-center p-5 animate-fade-in"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-[1180px] h-[88vh] flex flex-col rounded-[6px] bg-[#181818] border border-[#3c3c3c] shadow-2xl overflow-hidden animate-modal-in"
      >
        <div className="px-3.5 h-[38px] shrink-0 bg-[#1f1f1f] border-b border-[#2b2b2b] flex items-center justify-between gap-3">
          <div className="flex items-center gap-2.5 min-w-0">
            <span className="text-[12.5px] font-medium text-[#e0e0e0] truncate">{frameName}</span>
            {item.scan && (
              <span className="font-mono-num text-[11px] text-[#8b8b8b] shrink-0">
                {item.scan.width} × {item.scan.height}
              </span>
            )}
          </div>
          <div className="flex items-center gap-0.5">
            <IconButton
              variant="dark"
              onClick={() => {
                setFit(false);
                setZoom(Math.max(0.15, (fit ? 1 : zoom) / 1.25));
              }}
              className="w-[26px] h-[26px]"
            >
              <ZoomOut className="w-3.5 h-3.5" />
            </IconButton>
            <IconButton
              variant="dark"
              onClick={() => {
                if (fit) {
                  setFit(false);
                  setZoom(1);
                  setPan({ x: 0, y: 0 });
                } else {
                  setFit(true);
                  setZoom(1);
                  setPan({ x: 0, y: 0 });
                }
              }}
              className="h-[26px] px-2 text-[11px] font-mono-num"
            >
              <Maximize className="w-3 h-3" />
              {fit ? "适应" : `${Math.round(zoom * 100)}%`}
            </IconButton>
            <IconButton
              variant="dark"
              onClick={() => {
                setFit(false);
                setZoom(Math.min(8, (fit ? 1 : zoom) * 1.25));
              }}
              className="w-[26px] h-[26px]"
            >
              <ZoomIn className="w-3.5 h-3.5" />
            </IconButton>
            <span className="w-px h-3.5 bg-[#3c3c3c] mx-1" />
            <IconButton
              variant="dark"
              onClick={onClose}
              title="关闭 (Esc)"
              className="w-[26px] h-[26px]"
            >
              <X className="w-4 h-4" />
            </IconButton>
          </div>
        </div>

        <div
          onWheel={handleWheel}
          onPointerDown={(e) => {
            if (fit || !previewUrl) return;
            e.currentTarget.setPointerCapture(e.pointerId);
            setDragOrigin({ x: e.clientX - pan.x, y: e.clientY - pan.y });
          }}
          onPointerMove={(e) => {
            if (!dragOrigin) return;
            setPan({ x: e.clientX - dragOrigin.x, y: e.clientY - dragOrigin.y });
          }}
          onPointerUp={() => setDragOrigin(null)}
          onPointerLeave={() => setDragOrigin(null)}
          className={`flex-1 min-h-0 flex items-center justify-center overflow-hidden p-5 bg-[#121212] ${
            !fit ? (dragOrigin ? "cursor-grabbing" : "cursor-grab") : ""
          }`}
        >
          {previewUrl ? (
            <div
              className="border border-white/15 shadow-2xl"
              style={
                fit
                  ? { maxWidth: "100%", maxHeight: "100%" }
                  : {
                      transform: `translate(${pan.x}px, ${pan.y}px) scale(${zoom})`,
                    }
              }
            >
              <img
                src={previewUrl}
                alt={frameName}
                draggable={false}
                className={
                  fit ? "block max-w-full max-h-[calc(88vh-145px)] object-contain" : "block"
                }
              />
            </div>
          ) : (
            <span className="text-[#8b8b8b] text-[13px]">正在加载预览...</span>
          )}
        </div>

        {item.scan && item.scan.frames.length > 0 && (
          <TimelineDock
            darkSurface
            scan={item.scan}
            currentIndex={frameIndex}
            playing={playing}
            showExpand={false}
            onSelectIndex={onSelectIndex}
            onTogglePlay={onTogglePlay}
          />
        )}
      </div>
    </div>
  );
}
