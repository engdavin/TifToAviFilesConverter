import {
  AlertTriangle,
  ArrowLeftRight,
  Check,
  FolderOpen,
  Info,
  Keyboard,
  Play,
  PlayCircle,
  Settings,
  X,
  XCircle,
} from "lucide-react";
import type { DialogState, ShortcutRow } from "../types";
import { IconButton, KeyCombo } from "./Controls";

interface DialogModalProps {
  dialog: DialogState | null;
  onClose: () => void;
  onConfirmExit: () => void;
}

function renderShortcutIcon(icon: ShortcutRow["icon"]) {
  const cls = "w-[15px] h-[15px]";
  switch (icon) {
    case "open":
      return <FolderOpen className={cls} strokeWidth={1.6} />;
    case "export":
      return <Play className={cls} strokeWidth={1.6} />;
    case "settings":
      return <Settings className={cls} strokeWidth={1.6} />;
    case "play":
      return <PlayCircle className={cls} strokeWidth={1.6} />;
    case "step":
      return <ArrowLeftRight className={cls} strokeWidth={1.6} />;
    case "close":
      return <XCircle className={cls} strokeWidth={1.6} />;
  }
}

export function DialogModal({ dialog, onClose, onConfirmExit }: DialogModalProps) {
  if (!dialog) return null;

  const isError = dialog.kind === "error";
  const isWarn = dialog.kind === "warn" || dialog.kind === "confirm_exit";
  const isShortcuts = dialog.kind === "shortcuts";
  const iconColor = isError ? "var(--error)" : isWarn ? "var(--warn)" : "var(--primary)";

  return (
    <div
      onClick={() => {
        if (dialog.kind !== "confirm_exit") onClose();
      }}
      className="fixed inset-0 z-[60] bg-[var(--scrim)] flex items-center justify-center p-4 animate-fade-in"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className={`w-full rounded-[6px] bg-[var(--editor-bg)] border border-[var(--border-strong)] shadow-[var(--shadow-popover)] overflow-hidden animate-modal-in ${
          isShortcuts ? "max-w-[420px]" : "max-w-[490px]"
        }`}
      >
        <div className="px-4 h-[40px] bg-[var(--workbench-bg)] border-b border-[var(--border)] flex items-center justify-between gap-3">
          <div className="flex items-center gap-2">
            {isShortcuts ? (
              <Keyboard className="w-4 h-4 shrink-0" style={{ color: "var(--primary)" }} />
            ) : isError || isWarn ? (
              <AlertTriangle className="w-4 h-4 shrink-0" style={{ color: iconColor }} />
            ) : (
              <Info className="w-4 h-4 shrink-0" style={{ color: iconColor }} />
            )}
            <h3 className="text-[13px] font-semibold text-[var(--text)]">{dialog.title}</h3>
          </div>
          <IconButton onClick={onClose} className="w-[24px] h-[24px]">
            <X className="w-3.5 h-3.5" />
          </IconButton>
        </div>

        <div className="px-4 py-3.5 max-h-[320px] overflow-y-auto selectable">
          {isShortcuts && dialog.shortcuts ? (
            <div className="space-y-0.5">
              {dialog.shortcuts.map((row) => (
                <div
                  key={row.label}
                  className="w-full h-[31px] px-2 rounded-[4px] flex items-center justify-between gap-4 text-[13px] text-[var(--text-secondary)] hover:bg-[var(--surface-subtle)] hover:text-[var(--text)] transition-colors"
                >
                  <span className="flex items-center gap-2.5 min-w-0">
                    <span className="text-[var(--muted)] flex items-center shrink-0">
                      {renderShortcutIcon(row.icon)}
                    </span>
                    <span className="truncate">{row.label}</span>
                  </span>
                  <KeyCombo keys={row.keys} sep={row.sep} />
                </div>
              ))}
            </div>
          ) : (
            <pre className="whitespace-pre-wrap break-words font-sans text-[12.5px] text-[var(--text)] leading-relaxed m-0">
              {dialog.message}
            </pre>
          )}
        </div>

        <div className="px-4 h-[42px] border-t border-[var(--border)] bg-[var(--workbench-bg)] flex items-center justify-end gap-2">
          {dialog.kind === "confirm_exit" ? (
            <>
              <IconButton
                variant="secondary"
                onClick={onClose}
                className="h-[26px] px-3 text-[12px]"
              >
                取消
              </IconButton>
              <IconButton
                variant="danger"
                onClick={onConfirmExit}
                className="h-[26px] px-3 text-[12px]"
              >
                <X className="w-3 h-3" />
                退出
              </IconButton>
            </>
          ) : (
            <IconButton
              variant="primary"
              onClick={onClose}
              className="h-[26px] px-3.5 text-[12px]"
            >
              <Check className="w-3 h-3" />
              确定
            </IconButton>
          )}
        </div>
      </div>
    </div>
  );
}
