import { useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  Check,
  Minus,
  PanelBottom,
  PanelLeft,
  PanelRight,
  Play,
  Search,
  Square,
  X,
} from "lucide-react";
import appLogo from "../assets/logo.png";
import type { AppMode } from "../types";
import { IconButton } from "./Controls";

interface HeaderBarProps {
  mode: AppMode;
  running: boolean;
  importing: boolean;
  scanning: boolean;
  ready: boolean;
  readyCount: number;
  sidebarOpen: boolean;
  logOpen: boolean;
  inspectorOpen: boolean;
  statusText: string;
  onToggleSidebar: () => void;
  onToggleLog: () => void;
  onToggleInspector: () => void;
  onAddClick: () => void;
  onStartExport: () => void;
  onCancelExport: () => void;
  onBrowseTifFolder: () => void;
  onBrowseAviFiles: () => void;
  onBrowseAviFolder: () => void;
  onSelectMode: (mode: AppMode) => void;
  onOpenSettings: () => void;
  onShowShortcuts: () => void;
  onShowAbout: () => void;
}

type OpenMenu = "file" | "help" | null;

function MenuDivider() {
  return <div className="my-1 border-t border-[var(--border)]" />;
}

interface MenuItemProps {
  label: string;
  shortcut?: string;
  checked?: boolean;
  disabled?: boolean;
  onClick: () => void;
}

function MenuItem({ label, shortcut, checked, disabled, onClick }: MenuItemProps) {
  return (
    <button
      type="button"
      role="menuitem"
      disabled={disabled}
      onClick={onClick}
      className="w-full h-[28px] px-2.5 flex items-center justify-between gap-5 text-[12px] text-[var(--text)] hover:bg-[var(--primary)] hover:text-white disabled:opacity-45 disabled:hover:bg-transparent disabled:hover:text-[var(--text)] transition-colors cursor-pointer disabled:cursor-not-allowed text-left whitespace-nowrap group"
    >
      <span className="flex items-center gap-2 min-w-0">
        <span className="w-3.5 h-3.5 flex items-center justify-center shrink-0">
          {checked && <Check className="w-3.5 h-3.5" strokeWidth={2.2} />}
        </span>
        <span className="truncate">{label}</span>
      </span>
      {shortcut && (
        <span className="text-[11px] text-[var(--muted)] group-hover:text-white/85 font-mono-num shrink-0">
          {shortcut}
        </span>
      )}
    </button>
  );
}

function RestoreIcon() {
  return (
    <svg width="11" height="11" viewBox="0 0 12 12" fill="none" aria-hidden="true">
      <path
        d="M3.5 3.5V1.8a.8.8 0 0 1 .8-.8h5.9a.8.8 0 0 1 .8.8v5.9a.8.8 0 0 1-.8.8H8.5"
        stroke="currentColor"
        strokeWidth="1.1"
      />
      <rect
        x="1.2"
        y="3.5"
        width="7.3"
        height="7.3"
        rx="0.6"
        stroke="currentColor"
        strokeWidth="1.1"
      />
    </svg>
  );
}

export function HeaderBar({
  mode,
  running,
  importing,
  scanning,
  ready,
  readyCount,
  sidebarOpen,
  logOpen,
  inspectorOpen,
  statusText,
  onToggleSidebar,
  onToggleLog,
  onToggleInspector,
  onAddClick,
  onStartExport,
  onCancelExport,
  onBrowseTifFolder,
  onBrowseAviFiles,
  onBrowseAviFolder,
  onSelectMode,
  onOpenSettings,
  onShowShortcuts,
  onShowAbout,
}: HeaderBarProps) {
  const [openMenu, setOpenMenu] = useState<OpenMenu>(null);
  const [isMaximized, setIsMaximized] = useState(false);
  const menuContainerRef = useRef<HTMLDivElement>(null);

  // Sync window maximized state
  useEffect(() => {
    let cancelled = false;
    let unlistenResize: (() => void) | undefined;

    const syncMax = async () => {
      try {
        const win = getCurrentWindow();
        const max = await win.isMaximized();
        if (!cancelled) setIsMaximized(max);
      } catch {
        // Ignore in plain browser preview
      }
    };

    void syncMax();

    try {
      void getCurrentWindow()
        .onResized(() => {
          void syncMax();
        })
        .then((fn) => {
          if (cancelled) {
            fn();
            return;
          }
          unlistenResize = fn;
        })
        .catch(() => {});
    } catch {
      // Ignore in plain browser preview
    }

    return () => {
      cancelled = true;
      unlistenResize?.();
    };
  }, []);

  // Close dropdown menu on outside click or Escape (capture so Esc doesn't cancel export)
  useEffect(() => {
    if (!openMenu) return;

    const onMouseDown = (e: MouseEvent) => {
      if (
        menuContainerRef.current &&
        !menuContainerRef.current.contains(e.target as Node)
      ) {
        setOpenMenu(null);
      }
    };

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        setOpenMenu(null);
      }
    };

    window.addEventListener("mousedown", onMouseDown);
    window.addEventListener("keydown", onKeyDown, true);
    return () => {
      window.removeEventListener("mousedown", onMouseDown);
      window.removeEventListener("keydown", onKeyDown, true);
    };
  }, [openMenu]);

  const handleHeaderMouseDown = (e: React.MouseEvent<HTMLElement>) => {
    if (e.button !== 0) return;
    const target = e.target as HTMLElement | null;
    if (target?.closest("button, input, a, [role='menu'], [role='menuitem'], [data-no-drag]")) {
      return;
    }
    try {
      const win = getCurrentWindow();
      if (e.detail === 2) {
        void win.toggleMaximize().catch(() => {});
      } else {
        void win.startDragging().catch(() => {});
      }
    } catch {
      // Ignore in plain browser preview
    }
  };

  const runMenuAction = (fn: () => void) => {
    setOpenMenu(null);
    fn();
  };

  const handleMinimize = () => {
    try {
      void getCurrentWindow().minimize().catch(() => {});
    } catch {
      // Ignore in plain browser preview
    }
  };

  const handleToggleMaximize = () => {
    try {
      void getCurrentWindow().toggleMaximize().catch(() => {});
    } catch {
      // Ignore in plain browser preview
    }
  };

  const handleClose = () => {
    try {
      void getCurrentWindow().close().catch(() => {});
    } catch {
      // Ignore in plain browser preview
    }
  };

  const menuBtnCls = (active: boolean) =>
    `h-[26px] px-2.5 rounded-[5px] text-[12.5px] transition-colors cursor-pointer whitespace-nowrap ${
      active
        ? "bg-[var(--surface-hover)] text-[var(--text)]"
        : "text-[var(--text-secondary)] hover:bg-[var(--surface-hover)] hover:text-[var(--text)]"
    }`;

  return (
    <header
      onMouseDown={handleHeaderMouseDown}
      className="relative z-40 h-[40px] shrink-0 pl-3 pr-0 bg-[var(--workbench-bg)] border-b border-[var(--border)] flex items-center select-none"
    >
      {/* Left: Logo + File / Help menu bar */}
      <div ref={menuContainerRef} className="flex items-center gap-0.5 shrink-0">
        <img
          src={appLogo}
          alt="Logo"
          draggable={false}
          className="w-[20px] h-[20px] object-contain shrink-0 mr-1.5 select-none pointer-events-none"
        />

        {/* File Menu */}
        <div className="relative">
          <button
            type="button"
            className={menuBtnCls(openMenu === "file")}
            onClick={() => setOpenMenu((cur) => (cur === "file" ? null : "file"))}
            onMouseEnter={() => {
              if (openMenu !== null && openMenu !== "file") setOpenMenu("file");
            }}
          >
            文件
          </button>
          {openMenu === "file" && (
            <div
              role="menu"
              className="absolute left-0 top-[calc(100%+4px)] min-w-[228px] py-1 rounded-[6px] bg-[var(--tooltip-bg)] border border-[var(--tooltip-border)] shadow-[var(--shadow-popover)] z-50"
            >
              <MenuItem
                label="打开 TIF 文件夹..."
                shortcut="Ctrl+O"
                disabled={running}
                onClick={() => runMenuAction(onBrowseTifFolder)}
              />
              <MenuItem
                label="打开 AVI 文件..."
                disabled={running}
                onClick={() => runMenuAction(onBrowseAviFiles)}
              />
              <MenuItem
                label="打开含 AVI 目录..."
                disabled={running}
                onClick={() => runMenuAction(onBrowseAviFolder)}
              />
              <MenuDivider />
              <MenuItem
                label="TIF → AVI 模式"
                checked={mode === "tif"}
                disabled={running}
                onClick={() => runMenuAction(() => onSelectMode("tif"))}
              />
              <MenuItem
                label="AVI → MP4 模式"
                checked={mode === "mp4"}
                disabled={running}
                onClick={() => runMenuAction(() => onSelectMode("mp4"))}
              />
              <MenuDivider />
              <MenuItem
                label="偏好设置与 FFmpeg..."
                shortcut="Ctrl+,"
                onClick={() => runMenuAction(onOpenSettings)}
              />
              <MenuDivider />
              <MenuItem
                label="退出"
                shortcut="Alt+F4"
                onClick={() => runMenuAction(handleClose)}
              />
            </div>
          )}
        </div>

        {/* Help Menu */}
        <div className="relative">
          <button
            type="button"
            className={menuBtnCls(openMenu === "help")}
            onClick={() => setOpenMenu((cur) => (cur === "help" ? null : "help"))}
            onMouseEnter={() => {
              if (openMenu !== null && openMenu !== "help") setOpenMenu("help");
            }}
          >
            帮助
          </button>
          {openMenu === "help" && (
            <div
              role="menu"
              className="absolute left-0 top-[calc(100%+4px)] min-w-[208px] py-1 rounded-[6px] bg-[var(--tooltip-bg)] border border-[var(--tooltip-border)] shadow-[var(--shadow-popover)] z-50"
            >
              <MenuItem
                label="快捷键说明"
                onClick={() => runMenuAction(onShowShortcuts)}
              />
              <MenuItem
                label="查看输出与日志"
                onClick={() => runMenuAction(onToggleLog)}
              />
              <MenuDivider />
              <MenuItem
                label="FFmpeg 环境配置"
                onClick={() => runMenuAction(onOpenSettings)}
              />
              <MenuItem
                label="关于本软件"
                onClick={() => runMenuAction(onShowAbout)}
              />
            </div>
          )}
        </div>
      </div>

      {/* Left flexible drag spacer */}
      <div className="flex-1 min-w-[16px] h-full" />

      {/* Center: Widened VS Code Command Center search bar */}
      <div className="flex-[3] max-w-[600px] min-w-[200px] flex items-center">
        <button
          type="button"
          disabled={running}
          onClick={onAddClick}
          title="点击选择目录或视频文件 (Ctrl/Cmd+O)"
          className="w-full h-[28px] px-3 rounded-[6px] bg-[var(--editor-bg)] border border-[var(--border-strong)]/75 hover:border-[var(--primary)]/65 flex items-center justify-between gap-2 text-[12px] text-[var(--text-secondary)] transition-colors cursor-pointer disabled:opacity-60 disabled:cursor-not-allowed"
        >
          <span className="flex items-center gap-2 min-w-0">
            <Search className="w-3.5 h-3.5 text-[var(--muted)] shrink-0" strokeWidth={1.75} />
            <span className="truncate tabular-nums text-left">
              {importing ? "正在扫描目录..." : statusText}
            </span>
          </span>
          <span className="hidden lg:inline-flex items-center pl-2.5 border-l border-[var(--border)] text-[11px] text-[var(--muted)] whitespace-nowrap shrink-0">
            {mode === "tif" ? "TIF → AVI" : "AVI → MP4"}
          </span>
        </button>
      </div>

      {/* Right flexible drag spacer */}
      <div className="flex-1 min-w-[16px] h-full" />

      {/* Right: Primary Export button + 3 layout toggles + Windows caption buttons */}
      <div className="flex items-center h-full shrink-0">
        {running ? (
          <button
            type="button"
            onClick={onCancelExport}
            title="取消当前导出 (Esc)"
            className="h-[26px] px-3 rounded-[5px] bg-[var(--error)] hover:opacity-90 text-white text-[12px] font-medium inline-flex items-center gap-1.5 whitespace-nowrap transition-opacity cursor-pointer"
          >
            <X className="w-3 h-3" strokeWidth={2.2} />
            <span>取消导出</span>
          </button>
        ) : (
          <button
            type="button"
            disabled={!ready || scanning}
            onClick={onStartExport}
            title="开始导出 (Ctrl/Cmd+Enter)"
            className="h-[26px] px-3 rounded-[5px] bg-[var(--primary)] hover:bg-[var(--primary-hover)] active:bg-[var(--primary-pressed)] text-white text-[12px] font-medium inline-flex items-center gap-1.5 whitespace-nowrap transition-colors cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed"
          >
            <Play className="w-3 h-3 fill-current" />
            <span>{readyCount > 1 ? `开始导出 (${readyCount})` : "开始导出"}</span>
          </button>
        )}

        <div className="flex items-center gap-0.5 ml-2.5">
          <IconButton
            active={sidebarOpen}
            onClick={onToggleSidebar}
            title="切换左侧资源管理器队列"
            className="w-[26px] h-[26px]"
          >
            <PanelLeft className="w-4 h-4" strokeWidth={1.6} />
          </IconButton>
          <IconButton
            active={logOpen}
            onClick={onToggleLog}
            title="切换底部输出日志面板"
            className="w-[26px] h-[26px]"
          >
            <PanelBottom className="w-4 h-4" strokeWidth={1.6} />
          </IconButton>
          <IconButton
            active={inspectorOpen}
            onClick={onToggleInspector}
            title="切换右侧输出设置栏"
            className="w-[26px] h-[26px]"
          >
            <PanelRight className="w-4 h-4" strokeWidth={1.6} />
          </IconButton>
        </div>

        {/* Windows Window Controls */}
        <div className="flex items-stretch h-full ml-2 border-l border-[var(--border)]">
          <button
            type="button"
            aria-label="最小化"
            title="最小化"
            onClick={handleMinimize}
            className="w-[44px] h-full flex items-center justify-center text-[var(--text-secondary)] hover:bg-[var(--surface-hover)] hover:text-[var(--text)] transition-colors cursor-pointer"
          >
            <Minus className="w-3.5 h-3.5" strokeWidth={1.6} />
          </button>
          <button
            type="button"
            aria-label={isMaximized ? "还原" : "最大化"}
            title={isMaximized ? "还原" : "最大化"}
            onClick={handleToggleMaximize}
            className="w-[44px] h-full flex items-center justify-center text-[var(--text-secondary)] hover:bg-[var(--surface-hover)] hover:text-[var(--text)] transition-colors cursor-pointer"
          >
            {isMaximized ? (
              <RestoreIcon />
            ) : (
              <Square className="w-3 h-3" strokeWidth={1.5} />
            )}
          </button>
          <button
            type="button"
            aria-label="关闭"
            title="关闭"
            onClick={handleClose}
            className="w-[46px] h-full flex items-center justify-center text-[var(--text-secondary)] hover:bg-[#e81123] hover:text-white transition-colors cursor-pointer"
          >
            <X className="w-4 h-4" strokeWidth={1.5} />
          </button>
        </div>
      </div>
    </header>
  );
}
