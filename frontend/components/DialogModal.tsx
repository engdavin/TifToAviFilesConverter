import { AlertTriangle, Check, Info, X } from "lucide-react";
import type { DialogState } from "../types";
import { IconButton } from "./Controls";

interface DialogModalProps {
  dialog: DialogState | null;
  onClose: () => void;
  onConfirmExit: () => void;
}

export function DialogModal({ dialog, onClose, onConfirmExit }: DialogModalProps) {
  if (!dialog) return null;

  const isError = dialog.kind === "error";
  const isWarn = dialog.kind === "warn" || dialog.kind === "confirm_exit";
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
        className="w-full max-w-[490px] rounded-[6px] bg-[var(--editor-bg)] border border-[var(--border-strong)] shadow-[var(--shadow-popover)] overflow-hidden animate-modal-in"
      >
        <div className="px-4 h-[40px] bg-[var(--workbench-bg)] border-b border-[var(--border)] flex items-center justify-between gap-3">
          <div className="flex items-center gap-2">
            {isError || isWarn ? (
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
          <pre className="whitespace-pre-wrap break-words font-sans text-[12.5px] text-[var(--text)] leading-relaxed m-0">
            {dialog.message}
          </pre>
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
