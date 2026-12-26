import { FileVideo, Images, Moon, Settings, Sun, Terminal } from "lucide-react";
import type { AppMode } from "../types";

interface ActivityBarProps {
  mode: AppMode;
  running: boolean;
  sidebarOpen: boolean;
  logOpen: boolean;
  errorCount: number;
  tifCount: number;
  mp4Count: number;
  darkMode: boolean;
  onSelectMode: (mode: AppMode) => void;
  onToggleLog: () => void;
  onToggleTheme: () => void;
  onOpenSettings: () => void;
}

export function ActivityBar({
  mode,
  running,
  sidebarOpen,
  logOpen,
  errorCount,
  tifCount,
  mp4Count,
  darkMode,
  onSelectMode,
  onToggleLog,
  onToggleTheme,
  onOpenSettings,
}: ActivityBarProps) {
  const navBtn = (
    active: boolean,
    icon: React.ReactNode,
    title: string,
    count: number,
    disabled: boolean,
    onClick: () => void,
  ) => (
    <button
      type="button"
      title={title}
      disabled={disabled}
      onClick={onClick}
      className={`relative w-full h-[46px] flex items-center justify-center transition-colors cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed ${
        active && sidebarOpen
          ? "text-[var(--text)]"
          : active
            ? "text-[var(--text-secondary)] hover:text-[var(--text)]"
            : "text-[var(--muted)] hover:text-[var(--text)]"
      }`}
    >
      {active && sidebarOpen && (
        <span className="absolute left-0 top-0 bottom-0 w-[2px] bg-[var(--primary)]" />
      )}
      {icon}
      {count > 0 && (
        <span className="absolute right-2 bottom-2 min-w-[16px] h-[16px] px-1 rounded-full bg-[var(--primary)] text-white text-[10px] font-semibold flex items-center justify-center leading-none tabular-nums">
          {count > 99 ? "99+" : count}
        </span>
      )}
    </button>
  );

  return (
    <nav
      aria-label="主活动栏"
      className="w-[48px] shrink-0 h-full bg-[var(--workbench-bg)] border-r border-[var(--border)] flex flex-col justify-between"
    >
      <div className="flex flex-col">
        {navBtn(
          mode === "tif",
          <Images className="w-[21px] h-[21px]" strokeWidth={1.6} />,
          "TIF → AVI 序列工作区（再次点击展开/收起侧栏）",
          tifCount,
          running && mode !== "tif",
          () => onSelectMode("tif"),
        )}
        {navBtn(
          mode === "mp4",
          <FileVideo className="w-[21px] h-[21px]" strokeWidth={1.6} />,
          "AVI → MP4 无损转换工作区（再次点击展开/收起侧栏）",
          mp4Count,
          running && mode !== "mp4",
          () => onSelectMode("mp4"),
        )}
      </div>

      <div className="flex flex-col pb-1">
        <button
          type="button"
          title="输出与日志面板"
          onClick={onToggleLog}
          className={`relative w-full h-[42px] flex items-center justify-center transition-colors cursor-pointer ${
            logOpen
              ? "text-[var(--primary)]"
              : "text-[var(--muted)] hover:text-[var(--text)]"
          }`}
        >
          <Terminal className="w-[19px] h-[19px]" strokeWidth={1.6} />
          {errorCount > 0 && (
            <span className="absolute right-2.5 top-2.5 w-2 h-2 rounded-full bg-[var(--error)]" />
          )}
        </button>

        <button
          type="button"
          title={darkMode ? "切换为 VS Code Light Modern" : "切换为 VS Code Dark Modern"}
          onClick={onToggleTheme}
          className="w-full h-[42px] flex items-center justify-center text-[var(--muted)] hover:text-[var(--text)] transition-colors cursor-pointer"
        >
          {darkMode ? (
            <Sun className="w-[19px] h-[19px]" strokeWidth={1.6} />
          ) : (
            <Moon className="w-[19px] h-[19px]" strokeWidth={1.6} />
          )}
        </button>

        <button
          type="button"
          title="偏好设置"
          onClick={onOpenSettings}
          className="w-full h-[42px] flex items-center justify-center text-[var(--muted)] hover:text-[var(--text)] transition-colors cursor-pointer"
        >
          <Settings className="w-[19px] h-[19px]" strokeWidth={1.6} />
        </button>
      </div>
    </nav>
  );
}
