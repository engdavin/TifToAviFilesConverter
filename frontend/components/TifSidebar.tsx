import {
  CheckSquare,
  FolderPlus,
  Image as ImageIcon,
  Loader2,
  RefreshCw,
  Trash2,
  X,
} from "lucide-react";
import type { TifQueueItem } from "../types";
import { Badge, IconButton } from "./Controls";

interface TifSidebarProps {
  items: TifQueueItem[];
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

export function TifSidebar({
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
}: TifSidebarProps) {
  const checkedCount = items.filter((i) => i.checked).length;
  const allChecked = items.length > 0 && checkedCount === items.length;
  const hasDone = items.some((i) => i.status === "done");

  return (
    <aside className="w-[244px] shrink-0 h-full flex flex-col bg-[var(--workbench-bg)] border-r border-[var(--border)]">
      {/* Explorer Header */}
      <div className="h-[35px] shrink-0 px-3 border-b border-[var(--border)] flex items-center justify-between gap-1">
        <div className="flex items-center gap-1.5 min-w-0">
          <span className="text-[11px] font-semibold uppercase tracking-[0.04em] text-[var(--muted)] truncate">
            输入序列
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
            title="添加 TIF 目录"
            className="w-[22px] h-[22px]"
          >
            <FolderPlus className="w-3.5 h-3.5" />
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
            title="重新扫描全部序列"
            className="w-[22px] h-[22px]"
          >
            <RefreshCw className="w-3.5 h-3.5" />
          </IconButton>
          <IconButton
            disabled={running || checkedCount === 0}
            onClick={onRemoveChecked}
            title="移除已勾选序列"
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
            <p className="leading-relaxed">尚未添加图像序列文件夹。</p>
            <button
              type="button"
              onClick={onAdd}
              className="w-full h-[28px] rounded-[4px] bg-[var(--primary)] hover:bg-[var(--primary-hover)] text-white text-[12px] font-medium cursor-pointer transition-colors"
            >
              打开文件夹
            </button>
          </div>
        ) : (
          items.map((item) => {
            const active = item.id === selectedId;
            let badge: {
              text: string;
              tone: "neutral" | "primary" | "success" | "warn" | "error";
              tip?: string;
            } = { text: "待扫", tone: "neutral" };
            if (item.status === "queued") badge = { text: "排队", tone: "neutral" };
            else if (item.status === "running")
              badge = { text: `${Math.round(item.progress)}%`, tone: "primary" };
            else if (item.status === "done")
              badge = {
                text: "完成",
                tone: "success",
                tip: item.result
                  ? `${item.result.added_frames} 帧 · ${(item.result.file_size_bytes / 1048576).toFixed(2)} MB`
                  : undefined,
              };
            else if (item.status === "failed")
              badge = { text: "失败", tone: "error", tip: item.errorMsg ?? undefined };
            else if (item.status === "cancelled") badge = { text: "取消", tone: "neutral" };
            else if (item.scanError) badge = { text: "无效", tone: "error", tip: item.scanError };
            else if (item.scan) {
              if (item.scan.missing_indices_count > 0) {
                badge = {
                  text: `缺${item.scan.missing_indices_count}`,
                  tone: "warn",
                  tip: `索引 ${item.scan.start_index} ~ ${item.scan.end_index} 缺失 ${item.scan.missing_indices_count} 帧`,
                };
              } else {
                badge = { text: "连续", tone: "success" };
              }
            }

            return (
              <div
                key={item.id}
                onClick={() => onSelect(item.id)}
                className={`group relative px-2.5 py-1.5 cursor-pointer transition-colors ${
                  active
                    ? "bg-[var(--list-active-bg)] text-[var(--text)]"
                    : "hover:bg-[var(--surface-hover)] text-[var(--text-secondary)]"
                }`}
              >
                {active && (
                  <span className="absolute left-0 top-0 bottom-0 w-[2px] bg-[var(--list-active-border)]" />
                )}
                <div className="flex items-center gap-2">
                  <input
                    type="checkbox"
                    checked={item.checked}
                    disabled={running}
                    onClick={(e) => e.stopPropagation()}
                    onChange={() => onToggleCheck(item.id)}
                    className="w-3.5 h-3.5 rounded-[2px] accent-[var(--primary)] shrink-0 cursor-pointer"
                  />
                  <div className="w-[30px] h-[30px] rounded-[3px] overflow-hidden shrink-0 bg-[var(--editor-bg)] border border-[var(--border-strong)] flex items-center justify-center">
                    {item.thumbUrl ? (
                      <img
                        src={item.thumbUrl}
                        alt=""
                        className="w-full h-full object-cover"
                        draggable={false}
                      />
                    ) : (
                      <ImageIcon className="w-3.5 h-3.5 text-[var(--muted)]" />
                    )}
                  </div>
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center justify-between gap-1">
                      <span
                        title={item.folderPath}
                        className="text-[12.5px] font-medium text-[var(--text)] truncate"
                      >
                        {item.folderName}
                      </span>
                      {!running && (
                        <button
                          type="button"
                          title="移除此序列"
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
                        {item.scan
                          ? `${item.scan.frames.length}帧 · ${item.scan.width}×${item.scan.height}`
                          : item.scanning
                            ? "扫描中..."
                            : "无效"}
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
