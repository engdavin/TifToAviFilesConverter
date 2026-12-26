import { CheckSquare, FilePlus2, Loader2, RefreshCw, Trash2, X } from "lucide-react";
import { formatBytes, type Mp4QueueItem } from "../types";
import { Badge, IconButton } from "./Controls";

interface Mp4SidebarProps {
  items: Mp4QueueItem[];
  selectedId: string | null;
  running: boolean;
  onAdd: () => void;
  onSelect: (id: string) => void;
  onToggleCheck: (id: string) => void;
  onRemoveOne: (id: string) => void;
  onRescanAll: () => void;
  onToggleAll: () => void;
  onClearDone: () => void;
  onRemoveChecked: () => void;
}

export function Mp4Sidebar({
  items,
  selectedId,
  running,
  onAdd,
  onSelect,
  onToggleCheck,
  onRemoveOne,
  onRescanAll,
  onToggleAll,
  onClearDone,
  onRemoveChecked,
}: Mp4SidebarProps) {
  const checkedCount = items.filter((i) => i.checked).length;
  const allChecked = items.length > 0 && checkedCount === items.length;
  const hasDone = items.some((i) => i.status === "done");

  return (
    <aside className="w-[244px] shrink-0 h-full flex flex-col bg-[var(--workbench-bg)] border-r border-[var(--border)]">
      {/* Explorer Header */}
      <div className="h-[35px] shrink-0 px-3 border-b border-[var(--border)] flex items-center justify-between gap-1">
        <div className="flex items-center gap-1.5 min-w-0">
          <span className="text-[11px] font-semibold uppercase tracking-[0.04em] text-[var(--muted)] truncate">
            AVI 队列
          </span>
          {items.length > 0 && (
            <Badge tone="neutral">
              {checkedCount}/{items.length}
            </Badge>
          )}
        </div>
        <div className="flex items-center gap-0.5 shrink-0">
          <IconButton
            disabled={running}
            onClick={onAdd}
            title="添加 AVI 文件"
            className="w-[22px] h-[22px]"
          >
            <FilePlus2 className="w-3.5 h-3.5" />
          </IconButton>
          <IconButton
            disabled={running || items.length === 0}
            onClick={onToggleAll}
            title={allChecked ? "取消全选" : "全选"}
            className="w-[22px] h-[22px]"
          >
            <CheckSquare className="w-3.5 h-3.5" />
          </IconButton>
          <IconButton
            disabled={running || items.length === 0}
            onClick={onRescanAll}
            title="重新解析队列中的全部 AVI"
            className="w-[22px] h-[22px]"
          >
            <RefreshCw className="w-3.5 h-3.5" />
          </IconButton>
          <IconButton
            disabled={running || checkedCount === 0}
            onClick={onRemoveChecked}
            title="移除已勾选 AVI"
            className="w-[22px] h-[22px]"
          >
            <Trash2 className="w-3.5 h-3.5" />
          </IconButton>
        </div>
      </div>

      {/* Edge-to-edge VS Code List */}
      <div className="flex-1 overflow-y-auto py-1">
        {items.length === 0 ? (
          <div className="px-4 py-6 text-[12px] text-[var(--muted)] space-y-2.5">
            <p className="leading-relaxed">尚未添加 .avi 视频文件。</p>
            <button
              type="button"
              onClick={onAdd}
              className="w-full h-[28px] rounded-[4px] bg-[var(--primary)] hover:bg-[var(--primary-hover)] text-white text-[12px] font-medium cursor-pointer transition-colors"
            >
              添加 AVI 文件
            </button>
          </div>
        ) : (
          items.map((item) => {
            const active = item.id === selectedId;
            let badge: {
              text: string;
              tone: "neutral" | "primary" | "success" | "warn" | "error";
              tip?: string;
            } = { text: "待检", tone: "neutral" };
            if (item.status === "queued") badge = { text: "排队", tone: "neutral" };
            else if (item.status === "running")
              badge = { text: `${Math.round(item.progress)}%`, tone: "primary" };
            else if (item.status === "done")
              badge = {
                text: "完成",
                tone: "success",
                tip: item.result
                  ? `${formatBytes(item.result.source_size_bytes)} → ${formatBytes(item.result.output_size_bytes)}`
                  : undefined,
              };
            else if (item.status === "failed")
              badge = { text: "失败", tone: "error", tip: item.errorMsg ?? undefined };
            else if (item.status === "cancelled") badge = { text: "取消", tone: "neutral" };
            else if (item.info)
              badge = {
                text: item.info.info.codec,
                tone: item.info.remux_safe ? "success" : "primary",
              };
            else if (item.scanError) badge = { text: "未知", tone: "warn", tip: item.scanError };

            return (
              <div
                key={item.id}
                onClick={() => onSelect(item.id)}
                className={`group relative px-2.5 py-2 cursor-pointer transition-colors ${
                  active
                    ? "bg-[var(--list-active-bg)] text-[var(--text)]"
                    : "hover:bg-[var(--surface-hover)] text-[var(--text-secondary)]"
                }`}
              >
                {active && (
                  <span className="absolute left-0 top-0 bottom-0 w-[2px] bg-[var(--list-active-border)]" />
                )}
                <div className="flex items-start gap-2">
                  <input
                    type="checkbox"
                    checked={item.checked}
                    disabled={running}
                    onClick={(e) => e.stopPropagation()}
                    onChange={() => onToggleCheck(item.id)}
                    className="w-3.5 h-3.5 mt-0.5 rounded-[2px] accent-[var(--primary)] shrink-0 cursor-pointer"
                  />
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center justify-between gap-1">
                      <span
                        title={item.inputPath}
                        className="text-[12.5px] font-medium text-[var(--text)] truncate"
                      >
                        {item.fileName}
                      </span>
                      {!running && (
                        <button
                          type="button"
                          title="移除此文件"
                          onClick={(e) => {
                            e.stopPropagation();
                            onRemoveOne(item.id);
                          }}
                          className="opacity-0 group-hover:opacity-100 w-4 h-4 rounded-[3px] flex items-center justify-center text-[var(--muted)] hover:text-[var(--error)] hover:bg-[var(--error-soft)] transition-opacity shrink-0 cursor-pointer"
                        >
                          <X className="w-3 h-3" />
                        </button>
                      )}
                    </div>
                    <div className="mt-0.5 flex items-center justify-between gap-1">
                      <span className="font-mono-num text-[10.5px] text-[var(--muted)] truncate">
                        {item.info
                          ? `${item.info.info.width}×${item.info.info.height} · ${formatBytes(item.info.info.file_size_bytes)}`
                          : item.scanning
                            ? "解析中..."
                            : "头解析失败"}
                      </span>
                      {item.scanning ? (
                        <Loader2 className="w-3 h-3 text-[var(--primary)] animate-spin shrink-0" />
                      ) : (
                        <Badge tone={badge.tone} title={badge.tip}>
                          {badge.text}
                        </Badge>
                      )}
                    </div>
                  </div>
                </div>
                {item.status === "running" && (
                  <div className="mt-1.5 h-[2px] bg-[var(--border)] overflow-hidden">
                    <div
                      className="h-full bg-[var(--primary)] transition-[width] duration-150"
                      style={{ width: `${Math.min(100, Math.max(2, item.progress))}%` }}
                    />
                  </div>
                )}
              </div>
            );
          })
        )}
      </div>

      {hasDone && (
        <div className="px-2.5 py-1.5 border-t border-[var(--border)] flex items-center justify-end">
          <IconButton
            disabled={running}
            onClick={onClearDone}
            className="h-[22px] px-2 text-[11px]"
          >
            清除已完成项
          </IconButton>
        </div>
      )}
    </aside>
  );
}
