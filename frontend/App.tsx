import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { api, createJpegObjectUrl, PreviewUrlCache } from "./api";
import { ActivityBar } from "./components/ActivityBar";
import { BottomBar } from "./components/BottomBar";
import { DialogModal } from "./components/DialogModal";
import { HeaderBar } from "./components/HeaderBar";
import { LightboxModal } from "./components/LightboxModal";
import { Mp4Center } from "./components/Mp4Center";
import { Mp4Inspector } from "./components/Mp4Inspector";
import { Mp4Sidebar } from "./components/Mp4Sidebar";
import { SettingsModal } from "./components/SettingsModal";
import { TifInspector } from "./components/TifInspector";
import { TifSidebar } from "./components/TifSidebar";
import { TifViewport } from "./components/TifViewport";
import {
  ALL_PREFIX_TOKEN,
  baseName,
  dirName,
  formatBytes,
  formatFps,
  parseFps,
  type AppConfig,
  type AppMode,
  type DialogState,
  type ExportEvent,
  type FfmpegDownloadEvent,
  type FfmpegDownloadState,
  type FfmpegProbeDto,
  type LogEntry,
  type LogFilter,
  type Mp4Mode,
  type Mp4Preset,
  type Mp4QueueItem,
  type OutcomeSummary,
  type TifQueueItem,
} from "./types";

const DEFAULT_CONFIG: AppConfig = {
  input_folder: "",
  output_folder: "",
  batch_root: "",
  batch_output_dir: "",
  fps: 30,
  codec: "AUTO",
  resize_to_first: true,
  verify_output: true,
  dark_mode: false,
  ffmpeg_path: "",
  auto_export_mp4: false,
  mp4_mode: "visual_lossless",
  mp4_preset: "medium",
  mp4_faststart: true,
  mp4_keep_audio: true,
  mp4_keep_source_avi: true,
  mp4_output_dir: "",
};

function makeTime(): string {
  const d = new Date();
  const p = (n: number) => String(n).padStart(2, "0");
  return `${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}`;
}

export default function App() {
  const [config, setConfig] = useState<AppConfig>(DEFAULT_CONFIG);
  const [configPath, setConfigPath] = useState("");
  const [mode, setMode] = useState<AppMode>("tif");

  // Layout toggles (VS Code workbench defaults: Explorer sidebar open)
  const [sidebarOpen, setSidebarOpen] = useState(true);
  const [inspectorOpen, setInspectorOpen] = useState(true);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [lightboxOpen, setLightboxOpen] = useState(false);
  const [dragHover, setDragHover] = useState(false);

  // TIF -> AVI state
  const [tifItems, setTifItems] = useState<TifQueueItem[]>([]);
  const [tifSelectedId, setTifSelectedId] = useState<string | null>(null);
  const [importing, setImporting] = useState(false);

  // AVI -> MP4 state
  const [mp4Items, setMp4Items] = useState<Mp4QueueItem[]>([]);
  const [mp4SelectedId, setMp4SelectedId] = useState<string | null>(null);

  // Defaults synced with config
  const [defaultFpsText, setDefaultFpsText] = useState("30");
  const [defaultCodec, setDefaultCodec] = useState("AUTO");
  const [defaultResize, setDefaultResize] = useState(true);
  const [defaultVerify, setDefaultVerify] = useState(true);
  const [defaultAlsoMp4, setDefaultAlsoMp4] = useState(false);
  const [defaultMp4Mode, setDefaultMp4Mode] = useState<Mp4Mode>("visual_lossless");
  const [defaultMp4Preset, setDefaultMp4Preset] = useState<Mp4Preset>("medium");
  const [defaultMp4Faststart, setDefaultMp4Faststart] = useState(true);
  const [defaultMp4KeepAudio, setDefaultMp4KeepAudio] = useState(true);
  const [defaultMp4KeepSourceAvi, setDefaultMp4KeepSourceAvi] = useState(true);

  // FFmpeg probe & one-click download state
  const [ffmpegStatus, setFfmpegStatus] = useState<FfmpegProbeDto | null>(null);
  const [ffmpegProbing, setFfmpegProbing] = useState(false);
  const [managedFfmpegPath, setManagedFfmpegPath] = useState("");
  const [ffmpegDownload, setFfmpegDownload] = useState<FfmpegDownloadState>({
    active: false,
    stage: "",
    downloadedBytes: 0,
    totalBytes: 0,
    percent: 0,
    speedBps: 0,
    source: "",
    error: null,
  });

  // Preview state
  const [frameIndex, setFrameIndex] = useState(0);
  const [previewUrl, setPreviewUrl] = useState<string | null>(null);
  const [previewLoading, setPreviewLoading] = useState(false);
  const [previewError, setPreviewError] = useState<string | null>(null);
  const [playing, setPlaying] = useState(false);

  // Export & worker state
  const [running, setRunning] = useState(false);
  const [progressPercent, setProgressPercent] = useState(0);
  const [progressText, setProgressText] = useState("");
  const [outcome, setOutcome] = useState<OutcomeSummary | null>(null);

  // Logs & dialogs
  const [logs, setLogs] = useState<LogEntry[]>([]);
  const [logOpen, setLogOpen] = useState(false);
  const [logFilter, setLogFilter] = useState<LogFilter>("all");
  const [dialog, setDialog] = useState<DialogState | null>(null);

  // Refs for stable callbacks & cleanup
  const idCounterRef = useRef(1);
  const logIdRef = useRef(1);
  const previewTokenRef = useRef(0);
  const previewCacheRef = useRef(new PreviewUrlCache(96));
  const inFlightPreviewRef = useRef(new Map<string, Promise<string>>());
  const frameIndexRef = useRef(frameIndex);
  frameIndexRef.current = frameIndex;
  const thumbUrlsRef = useRef(new Map<string, string>());
  const allowCloseRef = useRef(false);

  const runningRef = useRef(running);
  runningRef.current = running;
  const modeRef = useRef(mode);
  modeRef.current = mode;
  const configRef = useRef(config);
  configRef.current = config;
  const tifItemsRef = useRef(tifItems);
  tifItemsRef.current = tifItems;
  const mp4ItemsRef = useRef(mp4Items);
  mp4ItemsRef.current = mp4Items;
  const tifSelectedIdRef = useRef(tifSelectedId);
  tifSelectedIdRef.current = tifSelectedId;

  const nextId = (prefix: string) => `${prefix}_${idCounterRef.current++}`;

  const appendLog = useCallback(
    (level: LogEntry["level"], message: string, time = makeTime()) => {
      if (level === "ERROR") {
        setLogOpen(true);
      }
      setLogs((prev) => [
        ...prev,
        { id: logIdRef.current++, time, level, message },
      ]);
    },
    [],
  );

  const persistConfig = useCallback((patch: Partial<AppConfig>) => {
    setConfig((prev) => {
      const next = { ...prev, ...patch };
      configRef.current = next;
      void api.saveConfig(next).catch(() => {});
      return next;
    });
  }, []);

  const probeFfmpeg = useCallback(async (customPath?: string) => {
    setFfmpegProbing(true);
    try {
      const res = await api.probeFfmpeg(customPath);
      setFfmpegStatus(res);
    } catch (e) {
      setFfmpegStatus({ ok: false, path: null, version: null, error: String(e) });
    } finally {
      setFfmpegProbing(false);
    }
  }, []);

  const startFfmpegDownload = useCallback(async () => {
    setFfmpegDownload({
      active: true,
      stage: "准备下载 FFmpeg...",
      downloadedBytes: 0,
      totalBytes: 0,
      percent: 0,
      speedBps: 0,
      source: "",
      error: null,
    });
    appendLog("INFO", "开始自动下载 FFmpeg...");
    try {
      await api.downloadFfmpeg((ev: FfmpegDownloadEvent) => {
        if (ev.event === "progress") {
          setFfmpegDownload({
            active: true,
            stage: ev.data.stage,
            downloadedBytes: ev.data.downloaded_bytes,
            totalBytes: ev.data.total_bytes,
            percent: ev.data.percent,
            speedBps: ev.data.speed_bps,
            source: ev.data.source,
            error: null,
          });
        } else if (ev.event === "finished") {
          setFfmpegDownload({
            active: false,
            stage: "",
            downloadedBytes: 0,
            totalBytes: 0,
            percent: 100,
            speedBps: 0,
            source: "",
            error: null,
          });
          setFfmpegStatus({
            ok: true,
            path: ev.data.path,
            version: ev.data.version,
            error: null,
          });
          if (configRef.current.ffmpeg_path.trim()) {
            persistConfig({ ffmpeg_path: "" });
          }
          appendLog("SUCCESS", `FFmpeg 自动安装完成: ${ev.data.version} (${ev.data.path})`);
        } else if (ev.event === "error") {
          setFfmpegDownload((prev) => ({
            ...prev,
            active: false,
            speedBps: 0,
            error: ev.data.message,
          }));
          appendLog("ERROR", `FFmpeg 自动下载失败: ${ev.data.message}`);
        } else if (ev.event === "cancelled") {
          setFfmpegDownload((prev) => ({
            ...prev,
            active: false,
            speedBps: 0,
            stage: "",
            error: null,
          }));
          appendLog("WARN", ev.data.message);
        }
      });
    } catch (e) {
      const msg = String(e);
      setFfmpegDownload((prev) => ({
        ...prev,
        active: false,
        speedBps: 0,
        error: msg,
      }));
      appendLog("ERROR", `启动 FFmpeg 下载失败: ${msg}`);
    }
  }, [appendLog, persistConfig]);

  const cancelFfmpegDownload = useCallback(() => {
    void api.cancelFfmpegDownload().catch(() => {});
  }, []);

  // Theme sync on documentElement
  useEffect(() => {
    document.documentElement.dataset.theme = config.dark_mode ? "dark" : "light";
  }, [config.dark_mode]);

  // Revoke object URLs on unmount
  useEffect(() => {
    const cache = previewCacheRef.current;
    const inFlight = inFlightPreviewRef.current;
    const thumbs = thumbUrlsRef.current;
    return () => {
      inFlight.clear();
      cache.clear();
      for (const u of thumbs.values()) {
        URL.revokeObjectURL(u);
      }
      thumbs.clear();
    };
  }, []);

  const selectedTif = useMemo(
    () => tifItems.find((i) => i.id === tifSelectedId) ?? null,
    [tifItems, tifSelectedId],
  );
  const selectedMp4 = useMemo(
    () => mp4Items.find((i) => i.id === mp4SelectedId) ?? null,
    [mp4Items, mp4SelectedId],
  );

  // ---------------- TIF Scan & Thumbnail Helpers ----------------

  const loadItemThumbnail = useCallback(async (itemId: string, firstFramePath: string) => {
    if (thumbUrlsRef.current.has(itemId)) return;
    try {
      const bytes = await api.getFramePreviewBytes(firstFramePath, 88, 88);
      const url = createJpegObjectUrl(bytes);
      const exists = tifItemsRef.current.some((i) => i.id === itemId);
      if (!exists) {
        URL.revokeObjectURL(url);
        return;
      }
      thumbUrlsRef.current.set(itemId, url);
      setTifItems((prev) => prev.map((it) => (it.id === itemId ? { ...it, thumbUrl: url } : it)));
    } catch {
      // Ignore thumbnail decode error silently
    }
  }, []);

  const scanTifItem = useCallback(
    async (
      itemId: string,
      folderPath: string,
      prefixOverride: string | undefined,
      silent: boolean,
      explicitOutDir?: string,
    ) => {
      setTifItems((prev) =>
        prev.map((it) => (it.id === itemId ? { ...it, scanning: true, scanError: null } : it)),
      );
      try {
        const outDir =
          explicitOutDir !== undefined
            ? explicitOutDir
            : configRef.current.output_folder || undefined;
        const scan = await api.scanTifSequence(folderPath, prefixOverride, outDir);
        previewCacheRef.current.deleteByPrefix(`${itemId}:`);
        setTifItems((prev) =>
          prev.map((it) => {
            if (it.id !== itemId) return it;
            const nextPrefix =
              prefixOverride !== undefined
                ? prefixOverride
                : scan.prefix || ALL_PREFIX_TOKEN;
            return {
              ...it,
              scanning: false,
              scanError: null,
              scan,
              prefix: nextPrefix,
              outputVideo: it.outputVideo || scan.suggested_output,
            };
          }),
        );
        if (scan.frames.length > 0) {
          void loadItemThumbnail(itemId, scan.frames[0].filepath);
        }
        if (tifSelectedIdRef.current === itemId) {
          setFrameIndex(0);
          setPreviewError(null);
        }
        if (!silent) {
          appendLog(
            "INFO",
            `[${scan.folder_name}] 扫描完成: ${scan.frames.length} 帧 | 前缀 '${scan.prefix || "全部"}' | ${scan.width}×${scan.height}`,
          );
        }
      } catch (err) {
        const msg = String(err);
        setTifItems((prev) =>
          prev.map((it) =>
            it.id === itemId ? { ...it, scanning: false, scan: null, scanError: msg } : it,
          ),
        );
        if (!silent) {
          appendLog("ERROR", `扫描失败: ${msg}`);
        }
      }
    },
    [appendLog, loadItemThumbnail],
  );

  const addOrSelectTifFolder = useCallback(
    (folderPath: string, explicitOutDir?: string, silent = false): string => {
      const existing = tifItemsRef.current.find((i) => i.folderPath === folderPath);
      if (existing) {
        setTifSelectedId(existing.id);
        return existing.id;
      }
      const id = nextId("tif");
      const folderName = baseName(folderPath);
      const newItem: TifQueueItem = {
        id,
        folderPath,
        folderName,
        prefix: "",
        outputVideo: "",
        fpsText: defaultFpsText,
        codec: defaultCodec,
        resizeToFirst: defaultResize,
        verifyOutput: defaultVerify,
        alsoExportMp4: defaultAlsoMp4,
        mp4Mode: defaultMp4Mode,
        mp4Preset: defaultMp4Preset,
        mp4Faststart: defaultMp4Faststart,
        checked: true,
        scan: null,
        scanning: true,
        scanError: null,
        status: "idle",
        progress: 0,
        errorMsg: null,
        result: null,
        thumbUrl: null,
      };
      setTifItems((prev) => {
        const next = [...prev, newItem];
        if (next.length > 1) setSidebarOpen(true);
        return next;
      });
      setTifSelectedId((prev) => (prev === null || tifItemsRef.current.length === 0 ? id : prev));
      setOutcome(null);
      void scanTifItem(id, folderPath, undefined, silent, explicitOutDir);
      return id;
    },
    [
      defaultAlsoMp4,
      defaultCodec,
      defaultFpsText,
      defaultMp4Faststart,
      defaultMp4Mode,
      defaultMp4Preset,
      defaultResize,
      defaultVerify,
      scanTifItem,
    ],
  );

  const importFolderSmart = useCallback(
    async (folderPath: string) => {
      if (runningRef.current) return;
      setImporting(true);
      setOutcome(null);
      try {
        const res = await api.importFolderSmart(folderPath);
        if (res.kind === "single" && res.folders.length > 0) {
          const id = addOrSelectTifFolder(res.folders[0], undefined, false);
          setTifSelectedId(id);
          setMode("tif");
          persistConfig({ input_folder: res.folders[0] });
        } else if (res.kind === "batch" && res.folders.length > 0) {
          const outDir = configRef.current.batch_output_dir.trim() || folderPath;
          let firstId: string | null = null;
          for (const sub of res.folders) {
            const id = addOrSelectTifFolder(sub, outDir, true);
            if (!firstId) firstId = id;
          }
          setSidebarOpen(true);
          setMode("tif");
          if (firstId) setTifSelectedId(firstId);
          persistConfig({ batch_root: folderPath });
          appendLog("INFO", `已从 ${folderPath} 导入 ${res.folders.length} 个子序列到队列`);
        } else {
          appendLog("WARN", `目录 ${folderPath} 下未找到 .tif/.tiff 序列`);
          setDialog({
            kind: "warn",
            title: "未找到 TIF 序列",
            message: `目录 ${folderPath} 及其直接子文件夹下未发现 .tif/.tiff 文件。`,
          });
        }
      } catch (err) {
        const msg = String(err);
        appendLog("ERROR", `目录扫描失败: ${msg}`);
        setDialog({ kind: "error", title: "扫描失败", message: msg });
      } finally {
        setImporting(false);
      }
    },
    [addOrSelectTifFolder, appendLog, persistConfig],
  );

  // ---------------- AVI Scan & Queue Helpers ----------------

  const scanAviItem = useCallback(async (itemId: string, filepath: string) => {
    setMp4Items((prev) =>
      prev.map((it) => (it.id === itemId ? { ...it, scanning: true, scanError: null } : it)),
    );
    try {
      const outDir = configRef.current.mp4_output_dir.trim() || undefined;
      const dto = await api.scanAviFile(filepath, outDir);
      setMp4Items((prev) =>
        prev.map((it) =>
          it.id === itemId
            ? {
                ...it,
                scanning: false,
                scanError: null,
                info: dto,
                outputMp4: it.outputMp4 || dto.suggested_mp4,
              }
            : it,
        ),
      );
    } catch (err) {
      setMp4Items((prev) =>
        prev.map((it) =>
          it.id === itemId ? { ...it, scanning: false, info: null, scanError: String(err) } : it,
        ),
      );
    }
  }, []);

  const importAviFiles = useCallback(
    (paths: string[]) => {
      if (runningRef.current || paths.length === 0) return;
      let firstId: string | null = null;
      let added = 0;
      const outDir = configRef.current.mp4_output_dir.trim();
      const toScan: { id: string; path: string }[] = [];

      for (const p of paths) {
        const existing = mp4ItemsRef.current.find((i) => i.inputPath === p);
        if (existing) {
          if (!firstId) firstId = existing.id;
          continue;
        }
        const id = nextId("avi");
        if (!firstId) firstId = id;
        const name = baseName(p);
        const stem = name.replace(/\.[^.]+$/, "") || "output";
        const defaultDir = outDir || dirName(p);
        const sep = defaultDir.includes("\\") ? "\\" : "/";
        const suggested = defaultDir ? `${defaultDir}${sep}${stem}.mp4` : `${stem}.mp4`;
        const newItem: Mp4QueueItem = {
          id,
          inputPath: p,
          fileName: name,
          outputMp4: suggested,
          mode: defaultMp4Mode,
          preset: defaultMp4Preset,
          faststart: defaultMp4Faststart,
          keepAudio: defaultMp4KeepAudio,
          keepSourceAvi: defaultMp4KeepSourceAvi,
          checked: true,
          info: null,
          scanning: true,
          scanError: null,
          status: "idle",
          progress: 0,
          errorMsg: null,
          result: null,
        };
        setMp4Items((prev) => {
          const next = [...prev, newItem];
          if (next.length > 1) setSidebarOpen(true);
          return next;
        });
        toScan.push({ id, path: p });
        added++;
      }

      if (firstId) setMp4SelectedId(firstId);
      setMode("mp4");
      setOutcome(null);
      if (toScan.length > 0) {
        appendLog("INFO", `已添加 ${added} 个 AVI 文件到转换队列`);
        for (const t of toScan) {
          void scanAviItem(t.id, t.path);
        }
      }
    },
    [
      appendLog,
      defaultMp4Faststart,
      defaultMp4KeepAudio,
      defaultMp4KeepSourceAvi,
      defaultMp4Mode,
      defaultMp4Preset,
      scanAviItem,
    ],
  );

  const importAviFolder = useCallback(
    async (folderPath: string) => {
      if (runningRef.current) return;
      try {
        const files = await api.listAviInFolder(folderPath);
        if (files.length === 0) {
          setDialog({
            kind: "warn",
            title: "未找到 AVI 文件",
            message: `目录 ${folderPath} 下未发现 .avi 文件。`,
          });
          return;
        }
        importAviFiles(files);
      } catch (err) {
        setDialog({ kind: "error", title: "读取目录失败", message: String(err) });
      }
    },
    [importAviFiles],
  );

  // ---------------- Startup Initialization ----------------

  useEffect(() => {
    let mounted = true;
    (async () => {
      try {
        const [cfg, cfgPath, managedPath] = await Promise.all([
          api.loadConfig(),
          api.getConfigPath(),
          api.getManagedFfmpegPath().catch(() => ""),
        ]);
        if (!mounted) return;
        setManagedFfmpegPath(managedPath);
        setConfig(cfg);
        configRef.current = cfg;
        setConfigPath(cfgPath);
        setDefaultFpsText(formatFps(cfg.fps));
        setDefaultCodec(cfg.codec);
        setDefaultResize(cfg.resize_to_first);
        setDefaultVerify(cfg.verify_output);
        setDefaultAlsoMp4(cfg.auto_export_mp4);
        setDefaultMp4Mode(cfg.mp4_mode);
        setDefaultMp4Preset(cfg.mp4_preset);
        setDefaultMp4Faststart(cfg.mp4_faststart);
        setDefaultMp4KeepAudio(cfg.mp4_keep_audio);
        setDefaultMp4KeepSourceAvi(cfg.mp4_keep_source_avi);
        void probeFfmpeg(cfg.ffmpeg_path);
      } catch (e) {
        appendLog("WARN", `加载配置失败，使用默认值: ${String(e)}`);
        void probeFfmpeg();
      }
    })();
    return () => {
      mounted = false;
    };
  }, [appendLog, probeFfmpeg]);

  // ---------------- Frame Preview Loader (deduped cache + frame-driven playback) ----------------

  const loadPreviewFrame = useCallback(
    (itemId: string, idx: number, filepath: string): Promise<string> => {
      const cacheKey = `${itemId}:${idx}`;
      const cached = previewCacheRef.current.get(cacheKey);
      if (cached) {
        return Promise.resolve(cached);
      }
      const existing = inFlightPreviewRef.current.get(cacheKey);
      if (existing) {
        return existing;
      }
      const promise = api
        .getFramePreviewBytes(filepath, 1280, 960)
        .then((bytes) => {
          const url = createJpegObjectUrl(bytes);
          if (!tifItemsRef.current.some((it) => it.id === itemId)) {
            URL.revokeObjectURL(url);
            throw new Error("序列已关闭");
          }
          previewCacheRef.current.set(cacheKey, url);
          return url;
        })
        .finally(() => {
          inFlightPreviewRef.current.delete(cacheKey);
        });
      inFlightPreviewRef.current.set(cacheKey, promise);
      return promise;
    },
    [],
  );

  // Static / manual scrubbing frame loader
  useEffect(() => {
    if (!selectedTif || !selectedTif.scan || selectedTif.scan.frames.length === 0) {
      setPreviewUrl(null);
      setPreviewLoading(false);
      setPreviewError(null);
      return;
    }
    if (playing) {
      return;
    }
    const clamped = Math.min(frameIndex, selectedTif.scan.frames.length - 1);
    const frame = selectedTif.scan.frames[clamped];
    const cacheKey = `${selectedTif.id}:${clamped}`;
    const cached = previewCacheRef.current.get(cacheKey);
    if (cached) {
      setPreviewUrl(cached);
      setPreviewLoading(false);
      setPreviewError(null);
      return;
    }

    const token = ++previewTokenRef.current;
    setPreviewLoading(true);
    const timer = window.setTimeout(async () => {
      try {
        const url = await loadPreviewFrame(selectedTif.id, clamped, frame.filepath);
        if (previewTokenRef.current !== token) return;
        setPreviewUrl(url);
        setPreviewError(null);
      } catch (err) {
        if (previewTokenRef.current !== token) return;
        setPreviewError(`第 ${clamped + 1} 帧预览失败: ${String(err)}`);
      } finally {
        if (previewTokenRef.current === token) {
          setPreviewLoading(false);
        }
      }
    }, 35);

    return () => {
      window.clearTimeout(timer);
    };
  }, [frameIndex, loadPreviewFrame, playing, selectedTif]);

  // Frame-driven playback loop with bounded 2-frame lookahead prefetch
  useEffect(() => {
    if (!playing || running || mode !== "tif") return;
    const scan = selectedTif?.scan;
    const total = scan?.frames.length ?? 0;
    if (total <= 1 || !selectedTif || !scan) {
      setPlaying(false);
      return;
    }

    previewTokenRef.current++;
    setPreviewLoading(false);

    const itemId = selectedTif.id;
    const frames = scan.frames;
    const parsed = parseFps(selectedTif.fpsText);
    const fps = Math.min(60, Math.max(1, parsed.value ?? 24));
    const frameDurationMs = 1000 / fps;

    let cancelled = false;
    let sleepTimer: number | undefined;
    let cur = Math.min(frameIndexRef.current, total - 1);

    const sleep = (ms: number) =>
      new Promise<void>((resolve) => {
        if (cancelled || ms <= 0) {
          resolve();
          return;
        }
        sleepTimer = window.setTimeout(() => {
          sleepTimer = undefined;
          resolve();
        }, ms);
      });

    const prefetch = (idx: number) => {
      const f = frames[idx];
      if (!f) return;
      void loadPreviewFrame(itemId, idx, f.filepath).catch(() => {});
    };

    void (async () => {
      while (!cancelled) {
        const startedAt = performance.now();
        const next = (cur + 1) % total;
        const nextPromise = loadPreviewFrame(itemId, next, frames[next].filepath);
        prefetch((next + 1) % total);
        if (total > 2) prefetch((next + 2) % total);

        try {
          const url = await nextPromise;
          const remaining = frameDurationMs - (performance.now() - startedAt);
          if (remaining > 1) {
            await sleep(remaining);
          }
          if (cancelled) break;
          cur = next;
          frameIndexRef.current = next;
          setFrameIndex(next);
          setPreviewUrl(url);
          setPreviewError(null);
        } catch (err) {
          if (cancelled) break;
          cur = next;
          frameIndexRef.current = next;
          setFrameIndex(next);
          setPreviewError(`第 ${next + 1} 帧预览失败: ${String(err)}`);
          await sleep(Math.min(frameDurationMs, 120));
        }
      }
    })();

    return () => {
      cancelled = true;
      if (sleepTimer !== undefined) {
        window.clearTimeout(sleepTimer);
        sleepTimer = undefined;
      }
    };
  }, [loadPreviewFrame, mode, playing, running, selectedTif]);

  // ---------------- Native Tauri Drag & Drop + Close Guard ----------------

  useEffect(() => {
    let unlistenDrag: (() => void) | undefined;
    let unlistenClose: (() => void) | undefined;
    let cancelled = false;

    void getCurrentWebview()
      .onDragDropEvent(async (event) => {
        if (cancelled) return;
        if (event.payload.type === "over" || event.payload.type === "enter") {
          if (!runningRef.current) setDragHover(true);
        } else if (event.payload.type === "leave") {
          setDragHover(false);
        } else if (event.payload.type === "drop") {
          setDragHover(false);
          if (runningRef.current || event.payload.paths.length === 0) return;
          try {
            const inspected = await api.inspectDroppedPaths(event.payload.paths);
            if (inspected.avi_files.length > 0) {
              importAviFiles(inspected.avi_files);
            }
            for (const dir of inspected.directories) {
              if (modeRef.current === "mp4") {
                await importAviFolder(dir);
              } else {
                await importFolderSmart(dir);
              }
            }
          } catch (err) {
            appendLog("ERROR", `处理拖放路径失败: ${String(err)}`);
          }
        }
      })
      .then((fn) => {
        if (cancelled) {
          fn();
          return;
        }
        unlistenDrag = fn;
      });

    void getCurrentWindow()
      .onCloseRequested((event) => {
        if (runningRef.current && !allowCloseRef.current) {
          event.preventDefault();
          setDialog({
            kind: "confirm_exit",
            title: "确认退出",
            message: "当前仍有视频导出任务正在运行，确定要取消并退出吗？",
          });
        }
      })
      .then((fn) => {
        if (cancelled) {
          fn();
          return;
        }
        unlistenClose = fn;
      });

    return () => {
      cancelled = true;
      unlistenDrag?.();
      unlistenClose?.();
    };
  }, [appendLog, importAviFiles, importAviFolder, importFolderSmart]);

  // ---------------- Dialog Pickers ----------------

  const browseTifFolder = useCallback(async () => {
    if (runningRef.current) return;
    const picked = await openDialog({
      directory: true,
      multiple: false,
      title: "选择 TIF 序列文件夹或批量根目录",
    });
    if (typeof picked === "string" && picked) {
      await importFolderSmart(picked);
    }
  }, [importFolderSmart]);

  const browseAviFiles = useCallback(async () => {
    if (runningRef.current) return;
    const picked = await openDialog({
      directory: false,
      multiple: true,
      title: "选择一个或多个 AVI 视频文件",
      filters: [
        { name: "AVI 视频文件", extensions: ["avi"] },
        { name: "所有文件", extensions: ["*"] },
      ],
    });
    if (Array.isArray(picked)) {
      importAviFiles(picked);
    } else if (typeof picked === "string" && picked) {
      importAviFiles([picked]);
    }
  }, [importAviFiles]);

  const browseAviFolder = useCallback(async () => {
    if (runningRef.current) return;
    const picked = await openDialog({
      directory: true,
      multiple: false,
      title: "选择包含 AVI 视频的文件夹",
    });
    if (typeof picked === "string" && picked) {
      await importAviFolder(picked);
    }
  }, [importAviFolder]);

  const browseTifOutput = useCallback(async (itemId: string) => {
    const it = tifItemsRef.current.find((i) => i.id === itemId);
    if (!it) return;
    const chosen = await saveDialog({
      title: "保存 AVI 视频文件",
      defaultPath: it.outputVideo || "output_video.avi",
      filters: [{ name: "AVI 视频文件", extensions: ["avi"] }],
    });
    if (chosen) {
      setTifItems((prev) =>
        prev.map((x) => (x.id === itemId ? { ...x, outputVideo: chosen } : x)),
      );
      setOutcome(null);
    }
  }, []);

  const browseMp4Output = useCallback(async (itemId: string) => {
    const it = mp4ItemsRef.current.find((i) => i.id === itemId);
    if (!it) return;
    const chosen = await saveDialog({
      title: "保存 MP4 视频文件",
      defaultPath: it.outputMp4 || "output.mp4",
      filters: [{ name: "MP4 视频文件", extensions: ["mp4"] }],
    });
    if (chosen) {
      setMp4Items((prev) =>
        prev.map((x) => (x.id === itemId ? { ...x, outputMp4: chosen } : x)),
      );
      setOutcome(null);
    }
  }, []);

  // ---------------- Export Execution ----------------

  const handleExportEvent = useCallback(
    (ev: ExportEvent) => {
      switch (ev.event) {
        case "log":
          appendLog(
            (["INFO", "WARN", "ERROR", "SUCCESS"].includes(ev.data.level)
              ? ev.data.level
              : "INFO") as LogEntry["level"],
            ev.data.message,
            ev.data.time,
          );
          break;
        case "item_status": {
          const d = ev.data;
          setTifItems((prev) =>
            prev.map((it) =>
              it.id === d.item_id
                ? {
                    ...it,
                    status: d.status,
                    progress: d.progress,
                    errorMsg: d.error,
                    result: d.tif_result ?? it.result,
                  }
                : it,
            ),
          );
          setMp4Items((prev) =>
            prev.map((it) =>
              it.id === d.item_id
                ? {
                    ...it,
                    status: d.status,
                    progress: d.progress,
                    errorMsg: d.error,
                    result: d.mp4_result ?? it.result,
                  }
                : it,
            ),
          );
          break;
        }
        case "progress": {
          const d = ev.data;
          setProgressPercent(d.percent);
          if (d.total_jobs === 1) {
            setProgressText(
              `${d.current}/${d.total} 帧 · 已用 ${d.elapsed_text} · 剩余约 ${d.eta_text} · ${d.label}`,
            );
          } else {
            setProgressText(
              `队列 ${d.job_index}/${d.total_jobs} · ${d.current}/${d.total} 帧 · 剩余约 ${d.eta_text} · ${d.label}`,
            );
          }
          break;
        }
        case "finished": {
          setRunning(false);
          setProgressPercent(100);
          if (ev.data.failed > 0) setLogOpen(true);
          setOutcome({
            succeeded: ev.data.succeeded,
            failed: ev.data.failed,
            totalJobs: ev.data.total_jobs,
            lastVideo: ev.data.last_video,
            lastDir: ev.data.last_dir,
            detail: ev.data.detail,
          });
          break;
        }
        case "cancelled": {
          setRunning(false);
          setOutcome(null);
          setProgressText("");
          appendLog("WARN", ev.data.message);
          break;
        }
      }
    },
    [appendLog],
  );

  const startTifExport = useCallback(
    async (retryFailedOnly = false) => {
      if (runningRef.current) return;
      const targets = tifItemsRef.current.filter((it) =>
        retryFailedOnly ? it.status === "failed" : it.checked && it.scan !== null,
      );
      if (targets.length === 0) {
        setDialog({
          kind: "warn",
          title: "没有可导出的序列",
          message: retryFailedOnly
            ? "当前队列中没有失败的任务。"
            : "请先添加并勾选至少一个有效的 TIF 图像序列。",
        });
        return;
      }

      const jobs = [];
      for (const it of targets) {
        const parsed = parseFps(it.fpsText);
        if (!parsed.value) {
          setDialog({
            kind: "warn",
            title: "参数错误",
            message: `[${it.folderName}] ${parsed.error}`,
          });
          return;
        }
        const out = it.outputVideo.trim().toLowerCase().endsWith(".avi")
          ? it.outputVideo.trim()
          : `${it.outputVideo.trim()}.avi`;
        jobs.push({
          item_id: it.id,
          name: it.folderName,
          input_folder: it.folderPath,
          output_video: out,
          prefix: it.prefix === ALL_PREFIX_TOKEN ? "" : it.prefix.trim(),
          fps: parsed.value,
          codec: it.codec,
          resize_to_first: it.resizeToFirst,
          verify_output: it.verifyOutput,
          also_export_mp4: it.alsoExportMp4,
          mp4_mode: it.mp4Mode,
          mp4_preset: it.mp4Preset,
          mp4_faststart: it.mp4Faststart,
          ffmpeg_path: configRef.current.ffmpeg_path,
        });
      }

      const first = jobs[0];
      persistConfig({
        input_folder: first.input_folder,
        output_folder: dirName(first.output_video),
        fps: first.fps,
        codec: first.codec,
        resize_to_first: first.resize_to_first,
        verify_output: first.verify_output,
        auto_export_mp4: first.also_export_mp4,
        mp4_mode: first.mp4_mode,
        mp4_preset: first.mp4_preset,
        mp4_faststart: first.mp4_faststart,
      });

      const targetIds = new Set(targets.map((t) => t.id));
      setTifItems((prev) =>
        prev.map((it) => (targetIds.has(it.id) ? { ...it, status: "queued", progress: 0 } : it)),
      );
      setPlaying(false);
      setRunning(true);
      setProgressPercent(0);
      setProgressText(`准备导出 ${jobs.length} 个序列...`);
      setOutcome(null);

      try {
        await api.startTifExport(jobs, handleExportEvent);
      } catch (err) {
        setRunning(false);
        setDialog({ kind: "error", title: "启动导出失败", message: String(err) });
      }
    },
    [handleExportEvent, persistConfig],
  );

  const startMp4Export = useCallback(
    async (retryFailedOnly = false) => {
      if (runningRef.current) return;
      const targets = mp4ItemsRef.current.filter((it) =>
        retryFailedOnly ? it.status === "failed" : it.checked,
      );
      if (targets.length === 0) {
        setDialog({
          kind: "warn",
          title: "没有可转换的 AVI",
          message: retryFailedOnly
            ? "当前队列中没有失败的 MP4 转换任务。"
            : "请先添加并勾选至少一个有效的 .avi 视频文件。",
        });
        return;
      }

      const jobs = targets.map((it) => ({
        item_id: it.id,
        name: it.fileName,
        input_avi: it.inputPath,
        output_mp4: it.outputMp4.trim().toLowerCase().endsWith(".mp4")
          ? it.outputMp4.trim()
          : `${it.outputMp4.trim()}.mp4`,
        mode: it.mode,
        preset: it.preset,
        faststart: it.faststart,
        keep_audio: it.keepAudio,
        keep_source_avi: it.keepSourceAvi,
        ffmpeg_path: configRef.current.ffmpeg_path,
      }));

      const first = jobs[0];
      persistConfig({
        mp4_mode: first.mode,
        mp4_preset: first.preset,
        mp4_faststart: first.faststart,
        mp4_keep_audio: first.keep_audio,
        mp4_keep_source_avi: first.keep_source_avi,
      });

      const targetIds = new Set(targets.map((t) => t.id));
      setMp4Items((prev) =>
        prev.map((it) => (targetIds.has(it.id) ? { ...it, status: "queued", progress: 0 } : it)),
      );
      setRunning(true);
      setProgressPercent(0);
      setProgressText(`准备转换 ${jobs.length} 个 AVI 文件...`);
      setOutcome(null);

      try {
        await api.startMp4Export(jobs, handleExportEvent);
      } catch (err) {
        setRunning(false);
        setDialog({ kind: "error", title: "启动转换失败", message: String(err) });
      }
    },
    [handleExportEvent, persistConfig],
  );

  // ---------------- Global Keyboard Shortcuts ----------------

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      const inInput =
        target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.tagName === "SELECT" ||
          target.isContentEditable);

      if (e.key === "Escape") {
        if (runningRef.current) {
          void api.cancelExport();
        } else if (dialog) {
          setDialog(null);
        } else if (lightboxOpen) {
          setLightboxOpen(false);
        } else if (settingsOpen) {
          setSettingsOpen(false);
        }
        return;
      }

      if (inInput) return;

      const mod = e.ctrlKey || e.metaKey;
      if (mod && e.key.toLowerCase() === "o" && !runningRef.current) {
        e.preventDefault();
        if (modeRef.current === "tif") void browseTifFolder();
        else void browseAviFiles();
      } else if (mod && e.key === "Enter" && !runningRef.current) {
        e.preventDefault();
        if (modeRef.current === "tif") void startTifExport(false);
        else void startMp4Export(false);
      } else if (mod && e.key === ",") {
        e.preventDefault();
        setSettingsOpen((v) => !v);
      } else if (e.code === "Space" && modeRef.current === "tif" && !runningRef.current) {
        const count = selectedTif?.scan?.frames.length ?? 0;
        if (count > 1) {
          e.preventDefault();
          setPlaying((p) => !p);
        }
      } else if (
        (e.key === "ArrowLeft" || e.key === "ArrowRight") &&
        modeRef.current === "tif" &&
        !runningRef.current &&
        selectedTif?.scan
      ) {
        e.preventDefault();
        setPlaying(false);
        const total = selectedTif.scan.frames.length;
        setFrameIndex((prev) =>
          Math.min(total - 1, Math.max(0, prev + (e.key === "ArrowRight" ? 1 : -1))),
        );
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [browseAviFiles, browseTifFolder, dialog, lightboxOpen, selectedTif, settingsOpen, startMp4Export, startTifExport]);

  // ---------------- Derived Bottom Summary ----------------

  const tifReadyItems = useMemo(
    () => tifItems.filter((i) => i.checked && i.scan !== null),
    [tifItems],
  );
  const mp4ReadyItems = useMemo(() => mp4Items.filter((i) => i.checked), [mp4Items]);

  const bottomSummary = useMemo(() => {
    if (mode === "tif") {
      if (tifReadyItems.length === 0) return { ready: false, count: 0, text: "等待添加 TIF 图像序列" };
      const totalFrames = tifReadyItems.reduce((acc, i) => acc + (i.scan?.frames.length ?? 0), 0);
      if (tifReadyItems.length === 1) {
        const it = tifReadyItems[0];
        const fps = parseFps(it.fpsText).value;
        const dur = fps ? `${(totalFrames / fps).toFixed(1)}s` : "--";
        const mp4Tag = it.alsoExportMp4 ? " · +MP4" : "";
        return {
          ready: true,
          count: 1,
          text: `已就绪 · ${totalFrames} 帧 · 预计 ${dur} · ${it.fpsText.trim()} FPS · ${it.codec}${mp4Tag}`,
        };
      }
      return {
        ready: true,
        count: tifReadyItems.length,
        text: `已就绪 · 已勾选 ${tifReadyItems.length} 个序列 · 共 ${totalFrames} 帧`,
      };
    }
    if (mp4ReadyItems.length === 0) return { ready: false, count: 0, text: "等待添加 AVI 视频文件" };
    const totalBytes = mp4ReadyItems.reduce(
      (acc, i) => acc + (i.info?.info.file_size_bytes ?? 0),
      0,
    );
    return {
      ready: true,
      count: mp4ReadyItems.length,
      text:
        mp4ReadyItems.length === 1
          ? `已就绪 · 1 个 AVI · ${formatBytes(totalBytes)}`
          : `已就绪 · 已勾选 ${mp4ReadyItems.length} 个 AVI · 共 ${formatBytes(totalBytes)}`,
    };
  }, [mode, mp4ReadyItems, tifReadyItems]);

  const anyScanning =
    mode === "tif"
      ? importing || tifItems.some((i) => i.scanning)
      : mp4Items.some((i) => i.scanning);

  // ---------------- Render ----------------

  return (
    <div className="relative h-screen w-screen flex flex-col overflow-hidden bg-[var(--editor-bg)] text-[var(--text)] ring-1 ring-inset ring-[var(--border)]">
      <HeaderBar
        mode={mode}
        running={running}
        sidebarOpen={sidebarOpen}
        logOpen={logOpen}
        inspectorOpen={inspectorOpen}
        onToggleSidebar={() => setSidebarOpen((v) => !v)}
        onToggleLog={() => setLogOpen((v) => !v)}
        onToggleInspector={() => setInspectorOpen((v) => !v)}
        onBrowseTifFolder={() => {
          if (mode !== "tif") {
            setPlaying(false);
            setMode("tif");
            setSidebarOpen(true);
            setOutcome(null);
          }
          void browseTifFolder();
        }}
        onBrowseAviFiles={() => {
          if (mode !== "mp4") {
            setPlaying(false);
            setMode("mp4");
            setSidebarOpen(true);
            setOutcome(null);
          }
          void browseAviFiles();
        }}
        onBrowseAviFolder={() => {
          if (mode !== "mp4") {
            setPlaying(false);
            setMode("mp4");
            setSidebarOpen(true);
            setOutcome(null);
          }
          void browseAviFolder();
        }}
        onShowShortcuts={() =>
          setDialog({
            kind: "shortcuts",
            title: "键盘快捷方式",
            message: "",
            shortcuts: [
              { icon: "open", label: "打开 TIF 文件夹 / AVI 文件", keys: ["Ctrl", "O"] },
              { icon: "export", label: "开始导出当前队列", keys: ["Ctrl", "Enter"] },
              { icon: "settings", label: "打开偏好设置", keys: ["Ctrl", ","] },
              { icon: "play", label: "播放 / 暂停帧序列预览", keys: ["Space"] },
              { icon: "step", label: "逐帧切换预览", keys: ["←", "→"], sep: "/" },
              { icon: "close", label: "取消导出 / 关闭弹窗", keys: ["Esc"] },
            ],
          })
        }
        onShowAbout={() =>
          setDialog({
            kind: "info",
            title: "关于 TIF 图像序列转 AVI / MP4 工具",
            message:
              "版本：v0.3.0\n引擎：Rust 核心编码引擎 + Tauri v2 桌面界面\n支持：TIF / TIFF 图像序列转 AVI（含同步无损 MP4）及 AVI 无损转 MP4 批量处理。",
          })
        }
      />

      <div className="flex-1 min-h-0 flex overflow-hidden">
        <ActivityBar
          mode={mode}
          running={running}
          sidebarOpen={sidebarOpen}
          tifCount={tifItems.length}
          mp4Count={mp4Items.length}
          darkMode={config.dark_mode}
          onSelectMode={(next) => {
            if (next === mode) {
              setSidebarOpen((v) => !v);
            } else {
              setPlaying(false);
              setMode(next);
              setSidebarOpen(true);
              setOutcome(null);
            }
          }}
          onToggleTheme={() => persistConfig({ dark_mode: !config.dark_mode })}
          onOpenSettings={() => setSettingsOpen(true)}
        />

        {sidebarOpen &&
          (mode === "tif" ? (
            <TifSidebar
              items={tifItems}
              selectedId={tifSelectedId}
              running={running}
              onAdd={() => void browseTifFolder()}
              onSelect={(id) => {
                setPlaying(false);
                setTifSelectedId(id);
                setFrameIndex(0);
              }}
              onToggleCheck={(id) =>
                setTifItems((prev) =>
                  prev.map((it) => (it.id === id ? { ...it, checked: !it.checked } : it)),
                )
              }
              onRemoveOne={(id) => {
                previewCacheRef.current.deleteByPrefix(`${id}:`);
                const thumb = thumbUrlsRef.current.get(id);
                if (thumb) {
                  URL.revokeObjectURL(thumb);
                  thumbUrlsRef.current.delete(id);
                }
                setTifItems((prev) => {
                  const next = prev.filter((it) => it.id !== id);
                  if (tifSelectedId === id) {
                    setTifSelectedId(next[0]?.id ?? null);
                    setFrameIndex(0);
                    setPlaying(false);
                  }
                  return next;
                });
                setOutcome(null);
              }}
              onRescanAll={() => {
                for (const it of tifItems) {
                  void scanTifItem(it.id, it.folderPath, it.prefix || undefined, true);
                }
              }}
              onToggleAll={() => {
                const allChecked = tifItems.every((i) => i.checked);
                setTifItems((prev) => prev.map((it) => ({ ...it, checked: !allChecked })));
              }}
              onClearDone={() => {
                setTifItems((prev) => {
                  const keep = prev.filter((it) => it.status !== "done");
                  if (!keep.some((i) => i.id === tifSelectedId)) {
                    setTifSelectedId(keep[0]?.id ?? null);
                    setFrameIndex(0);
                  }
                  return keep;
                });
              }}
              onRemoveChecked={() => {
                setTifItems((prev) => {
                  const keep = prev.filter((it) => !it.checked);
                  for (const rm of prev.filter((it) => it.checked)) {
                    previewCacheRef.current.deleteByPrefix(`${rm.id}:`);
                    const thumb = thumbUrlsRef.current.get(rm.id);
                    if (thumb) {
                      URL.revokeObjectURL(thumb);
                      thumbUrlsRef.current.delete(rm.id);
                    }
                  }
                  if (!keep.some((i) => i.id === tifSelectedId)) {
                    setTifSelectedId(keep[0]?.id ?? null);
                    setFrameIndex(0);
                    setPlaying(false);
                  }
                  return keep;
                });
                setOutcome(null);
              }}
            />
          ) : (
            <Mp4Sidebar
              items={mp4Items}
              selectedId={mp4SelectedId}
              running={running}
              onAdd={() => void browseAviFiles()}
              onSelect={(id) => setMp4SelectedId(id)}
              onToggleCheck={(id) =>
                setMp4Items((prev) =>
                  prev.map((it) => (it.id === id ? { ...it, checked: !it.checked } : it)),
                )
              }
              onRemoveOne={(id) => {
                setMp4Items((prev) => {
                  const next = prev.filter((it) => it.id !== id);
                  if (mp4SelectedId === id) setMp4SelectedId(next[0]?.id ?? null);
                  return next;
                });
                setOutcome(null);
              }}
              onRescanAll={() => {
                for (const it of mp4Items) {
                  void scanAviItem(it.id, it.inputPath);
                }
              }}
              onToggleAll={() => {
                const allChecked = mp4Items.every((i) => i.checked);
                setMp4Items((prev) => prev.map((it) => ({ ...it, checked: !allChecked })));
              }}
              onClearDone={() => {
                setMp4Items((prev) => {
                  const keep = prev.filter((it) => it.status !== "done");
                  if (!keep.some((i) => i.id === mp4SelectedId)) {
                    setMp4SelectedId(keep[0]?.id ?? null);
                  }
                  return keep;
                });
              }}
              onRemoveChecked={() => {
                setMp4Items((prev) => {
                  const keep = prev.filter((it) => !it.checked);
                  if (!keep.some((i) => i.id === mp4SelectedId)) {
                    setMp4SelectedId(keep[0]?.id ?? null);
                  }
                  return keep;
                });
                setOutcome(null);
              }}
            />
          ))}

        {mode === "tif" ? (
          <TifViewport
            items={tifItems}
            item={selectedTif}
            previewUrl={previewUrl}
            previewLoading={previewLoading}
            previewError={previewError}
            frameIndex={frameIndex}
            playing={playing}
            running={running}
            onSelectTab={(id) => {
              setPlaying(false);
              setTifSelectedId(id);
              setFrameIndex(0);
            }}
            onCloseTab={(id) => {
              previewCacheRef.current.deleteByPrefix(`${id}:`);
              const thumb = thumbUrlsRef.current.get(id);
              if (thumb) {
                URL.revokeObjectURL(thumb);
                thumbUrlsRef.current.delete(id);
              }
              setTifItems((prev) => {
                const next = prev.filter((it) => it.id !== id);
                if (tifSelectedId === id) {
                  setTifSelectedId(next[0]?.id ?? null);
                  setFrameIndex(0);
                  setPlaying(false);
                }
                return next;
              });
              setOutcome(null);
            }}
            onSelectFolder={() => void browseTifFolder()}
            onStartExport={() => void startTifExport(false)}
            onSelectIndex={(idx) => {
              setPlaying(false);
              setFrameIndex(idx);
            }}
            onTogglePlay={() => setPlaying((p) => !p)}
            onExpand={() => setLightboxOpen(true)}
          />
        ) : (
          <Mp4Center
            items={mp4Items}
            item={selectedMp4}
            running={running}
            ffmpegStatus={ffmpegStatus}
            ffmpegDownload={ffmpegDownload}
            onSelectTab={(id) => setMp4SelectedId(id)}
            onCloseTab={(id) => {
              setMp4Items((prev) => {
                const next = prev.filter((it) => it.id !== id);
                if (mp4SelectedId === id) setMp4SelectedId(next[0]?.id ?? null);
                return next;
              });
              setOutcome(null);
            }}
            onPickFiles={() => void browseAviFiles()}
            onPickFolder={() => void browseAviFolder()}
            onStartExport={() => void startMp4Export(false)}
            onPlayVideo={(p) =>
              void api
                .playVideo(p)
                .catch((e) => setDialog({ kind: "warn", title: "提示", message: String(e) }))
            }
            onOpenDir={(p) => void api.openInExplorer(p)}
            onDownloadFfmpeg={() => void startFfmpegDownload()}
            onCancelDownloadFfmpeg={cancelFfmpegDownload}
            onOpenSettings={() => setSettingsOpen(true)}
          />
        )}

        {inspectorOpen &&
          (mode === "tif" ? (
            <TifInspector
              item={selectedTif}
              queueCount={tifItems.length}
              running={running}
              defaults={{
                fpsText: defaultFpsText,
                codec: defaultCodec,
                resizeToFirst: defaultResize,
                verifyOutput: defaultVerify,
                alsoExportMp4: defaultAlsoMp4,
                mp4Mode: defaultMp4Mode,
                mp4Preset: defaultMp4Preset,
              }}
              ffmpegStatus={ffmpegStatus}
              ffmpegDownload={ffmpegDownload}
              onUpdateItem={(id, patch) => {
                setTifItems((prev) => prev.map((it) => (it.id === id ? { ...it, ...patch } : it)));
                setOutcome(null);
              }}
              onUpdateDefaults={(patch) => {
                if (patch.fpsText !== undefined) setDefaultFpsText(patch.fpsText);
                if (patch.codec !== undefined) setDefaultCodec(patch.codec);
                if (patch.resizeToFirst !== undefined) setDefaultResize(patch.resizeToFirst);
                if (patch.verifyOutput !== undefined) setDefaultVerify(patch.verifyOutput);
                if (patch.alsoExportMp4 !== undefined) setDefaultAlsoMp4(patch.alsoExportMp4);
                if (patch.mp4Mode !== undefined) setDefaultMp4Mode(patch.mp4Mode);
                if (patch.mp4Preset !== undefined) setDefaultMp4Preset(patch.mp4Preset);
              }}
              onRescanItem={(id, prefixOverride) => {
                const it = tifItems.find((x) => x.id === id);
                if (!it) return;
                void scanTifItem(
                  id,
                  it.folderPath,
                  prefixOverride !== undefined ? prefixOverride : it.prefix || undefined,
                  false,
                );
              }}
              onBrowseOutput={(id) => void browseTifOutput(id)}
              onOpenDir={(dir) => void api.openInExplorer(dir)}
              onApplyAll={() => {
                if (!selectedTif) return;
                setTifItems((prev) =>
                  prev.map((it) => ({
                    ...it,
                    fpsText: selectedTif.fpsText,
                    codec: selectedTif.codec,
                    resizeToFirst: selectedTif.resizeToFirst,
                    verifyOutput: selectedTif.verifyOutput,
                    alsoExportMp4: selectedTif.alsoExportMp4,
                    mp4Mode: selectedTif.mp4Mode,
                    mp4Preset: selectedTif.mp4Preset,
                    mp4Faststart: selectedTif.mp4Faststart,
                  })),
                );
                appendLog("INFO", "已将当前序列的参数与 MP4 设置应用到队列全部项目");
              }}
              onOpenSettings={() => setSettingsOpen(true)}
              onDownloadFfmpeg={() => void startFfmpegDownload()}
              onCancelDownloadFfmpeg={cancelFfmpegDownload}
            />
          ) : (
            <Mp4Inspector
              item={selectedMp4}
              queueCount={mp4Items.length}
              running={running}
              defaults={{
                mode: defaultMp4Mode,
                preset: defaultMp4Preset,
                faststart: defaultMp4Faststart,
                keepAudio: defaultMp4KeepAudio,
                keepSourceAvi: defaultMp4KeepSourceAvi,
              }}
              ffmpegStatus={ffmpegStatus}
              ffmpegProbing={ffmpegProbing}
              ffmpegDownload={ffmpegDownload}
              onUpdateItem={(id, patch) => {
                setMp4Items((prev) => prev.map((it) => (it.id === id ? { ...it, ...patch } : it)));
                setOutcome(null);
              }}
              onUpdateDefaults={(patch) => {
                if (patch.mode !== undefined) setDefaultMp4Mode(patch.mode);
                if (patch.preset !== undefined) setDefaultMp4Preset(patch.preset);
                if (patch.faststart !== undefined) setDefaultMp4Faststart(patch.faststart);
                if (patch.keepAudio !== undefined) setDefaultMp4KeepAudio(patch.keepAudio);
                if (patch.keepSourceAvi !== undefined)
                  setDefaultMp4KeepSourceAvi(patch.keepSourceAvi);
              }}
              onBrowseOutput={(id) => void browseMp4Output(id)}
              onOpenDir={(dir) => void api.openInExplorer(dir)}
              onApplyAll={() => {
                if (!selectedMp4) return;
                setMp4Items((prev) =>
                  prev.map((it) => ({
                    ...it,
                    mode: selectedMp4.mode,
                    preset: selectedMp4.preset,
                    faststart: selectedMp4.faststart,
                    keepAudio: selectedMp4.keepAudio,
                    keepSourceAvi: selectedMp4.keepSourceAvi,
                  })),
                );
                appendLog("INFO", "已将当前 AVI 的 MP4 转换参数应用到队列全部文件");
              }}
              onOpenSettings={() => setSettingsOpen(true)}
              onDownloadFfmpeg={() => void startFfmpegDownload()}
              onCancelDownloadFfmpeg={cancelFfmpegDownload}
            />
          ))}
      </div>

      <BottomBar
        mode={mode}
        running={running}
        scanning={anyScanning}
        ready={bottomSummary.ready}
        readyCount={bottomSummary.count}
        summaryText={bottomSummary.text}
        progressPercent={progressPercent}
        progressText={progressText}
        outcome={outcome}
        ffmpegStatus={ffmpegStatus}
        ffmpegDownload={ffmpegDownload}
        logs={logs}
        logOpen={logOpen}
        logFilter={logFilter}
        onToggleLog={() => setLogOpen((v) => !v)}
        onLogFilterChange={setLogFilter}
        onClearLogs={() => setLogs([])}
        onCopyLogs={() => {
          const content = logs.map((e) => `[${e.time}] [${e.level}] ${e.message}`).join("\n");
          void navigator.clipboard.writeText(content);
          appendLog("INFO", "已复制日志到剪贴板");
        }}
        onExportLogs={async () => {
          if (logs.length === 0) return;
          const chosen = await saveDialog({
            title: "导出运行日志",
            defaultPath: `tif_to_avi_log_${Date.now()}.txt`,
            filters: [{ name: "文本文件", extensions: ["txt"] }],
          });
          if (chosen) {
            const content = logs.map((e) => `[${e.time}] [${e.level}] ${e.message}\n`).join("");
            await api.exportLogFile(chosen, content);
            appendLog("INFO", `日志已导出至: ${chosen}`);
          }
        }}
        onOpenSettings={() => setSettingsOpen(true)}
        onStartExport={() =>
          mode === "tif" ? void startTifExport(false) : void startMp4Export(false)
        }
        onRetryFailed={() =>
          mode === "tif" ? void startTifExport(true) : void startMp4Export(true)
        }
        onCancelExport={() => void api.cancelExport()}
        onPlayVideo={(p) =>
          void api
            .playVideo(p)
            .catch((e) => setDialog({ kind: "warn", title: "提示", message: String(e) }))
        }
        onOpenDir={(p) => void api.openInExplorer(p)}
        onShowDetails={() => {
          if (!outcome) return;
          setDialog({
            kind: outcome.failed > 0 ? "warn" : "info",
            title: "导出结果详情",
            message: outcome.detail,
          });
        }}
      />

      <SettingsModal
        open={settingsOpen}
        darkMode={config.dark_mode}
        batchOutputDir={config.batch_output_dir}
        mp4OutputDir={config.mp4_output_dir}
        ffmpegPath={config.ffmpeg_path}
        ffmpegStatus={ffmpegStatus}
        ffmpegProbing={ffmpegProbing}
        ffmpegDownload={ffmpegDownload}
        managedFfmpegPath={managedFfmpegPath}
        configPath={configPath}
        onClose={() => setSettingsOpen(false)}
        onDarkModeChange={(dark) => persistConfig({ dark_mode: dark })}
        onBatchOutputDirChange={(dir) => persistConfig({ batch_output_dir: dir })}
        onPickBatchOutputDir={async () => {
          const picked = await openDialog({ directory: true, title: "选择批量默认输出目录" });
          if (typeof picked === "string") persistConfig({ batch_output_dir: picked });
        }}
        onMp4OutputDirChange={(dir) => persistConfig({ mp4_output_dir: dir })}
        onPickMp4OutputDir={async () => {
          const picked = await openDialog({ directory: true, title: "选择 MP4 批量默认输出目录" });
          if (typeof picked === "string") persistConfig({ mp4_output_dir: picked });
        }}
        onFfmpegPathChange={(p) => persistConfig({ ffmpeg_path: p })}
        onPickFfmpeg={async () => {
          const picked = await openDialog({
            directory: false,
            title: "选择 ffmpeg 可执行文件",
            filters: [{ name: "可执行文件", extensions: ["exe"] }],
          });
          if (typeof picked === "string") {
            persistConfig({ ffmpeg_path: picked });
            void probeFfmpeg(picked);
          }
        }}
        onProbeFfmpeg={() => void probeFfmpeg(config.ffmpeg_path)}
        onDownloadFfmpeg={() => void startFfmpegDownload()}
        onCancelDownloadFfmpeg={cancelFfmpegDownload}
        onOpenConfigDir={() => void api.openInExplorer(configPath)}
        onResetDefaults={() => {
          setDefaultFpsText("30");
          setDefaultCodec("AUTO");
          setDefaultResize(true);
          setDefaultVerify(true);
          setDefaultAlsoMp4(false);
          setDefaultMp4Mode("visual_lossless");
          setDefaultMp4Preset("medium");
          setDefaultMp4Faststart(true);
          setDefaultMp4KeepAudio(true);
          setDefaultMp4KeepSourceAvi(true);
          persistConfig({
            fps: 30,
            codec: "AUTO",
            resize_to_first: true,
            verify_output: true,
            auto_export_mp4: false,
            mp4_mode: "visual_lossless",
            mp4_preset: "medium",
            mp4_faststart: true,
            mp4_keep_audio: true,
            mp4_keep_source_avi: true,
            batch_output_dir: "",
            mp4_output_dir: "",
          });
        }}
      />

      <LightboxModal
        open={lightboxOpen}
        item={selectedTif}
        previewUrl={previewUrl}
        frameIndex={frameIndex}
        playing={playing}
        onClose={() => setLightboxOpen(false)}
        onSelectIndex={(idx) => {
          setPlaying(false);
          setFrameIndex(idx);
        }}
        onTogglePlay={() => setPlaying((p) => !p)}
      />

      <DialogModal
        dialog={dialog}
        onClose={() => setDialog(null)}
        onConfirmExit={async () => {
          setDialog(null);
          allowCloseRef.current = true;
          await api.cancelExport();
          await getCurrentWindow().destroy();
        }}
      />

      {/* Full-window drag overlay */}
      {dragHover && !running && (
        <div className="pointer-events-none fixed inset-0 z-[70] bg-[var(--primary)]/10 p-3 flex items-center justify-center animate-fade-in">
          <div className="w-full h-full rounded-[6px] border-2 border-dashed border-[var(--primary)] flex items-center justify-center bg-[var(--editor-bg)]/88">
            <span className="text-[17px] font-medium text-[var(--primary)]">
              {mode === "tif"
                ? "松开鼠标以载入 TIF 序列、批量目录或 AVI 文件"
                : "松开鼠标以添加 AVI 视频或含 AVI 目录"}
            </span>
          </div>
        </div>
      )}
    </div>
  );
}
