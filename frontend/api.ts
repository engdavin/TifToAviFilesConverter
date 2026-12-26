import { Channel, invoke } from "@tauri-apps/api/core";
import type {
  AppConfig,
  AviInfoDto,
  DroppedPathsDto,
  ExportEvent,
  FfmpegDownloadEvent,
  FfmpegProbeDto,
  Mp4Mode,
  Mp4Preset,
  ScanResultDto,
  SmartImportDto,
} from "./types";

export interface TifExportJobPayload {
  item_id: string;
  name: string;
  input_folder: string;
  output_video: string;
  prefix: string;
  fps: number;
  codec: string;
  resize_to_first: boolean;
  verify_output: boolean;
  also_export_mp4: boolean;
  mp4_mode: Mp4Mode;
  mp4_preset: Mp4Preset;
  mp4_faststart: boolean;
  ffmpeg_path: string;
}

export interface Mp4ExportJobPayload {
  item_id: string;
  name: string;
  input_avi: string;
  output_mp4: string;
  mode: Mp4Mode;
  preset: Mp4Preset;
  faststart: boolean;
  keep_audio: boolean;
  keep_source_avi: boolean;
  ffmpeg_path: string;
}

export const api = {
  loadConfig: () => invoke<AppConfig>("load_app_config"),
  saveConfig: (config: AppConfig) => invoke<boolean>("save_app_config", { config }),
  getConfigPath: () => invoke<string>("get_config_file_path"),
  probeFfmpeg: (customPath?: string) =>
    invoke<FfmpegProbeDto>("probe_ffmpeg_cmd", { customPath: customPath?.trim() || null }),
  getManagedFfmpegPath: () => invoke<string>("get_managed_ffmpeg_path_cmd"),
  downloadFfmpeg: (onEvent: (ev: FfmpegDownloadEvent) => void) => {
    const ch = new Channel<FfmpegDownloadEvent>();
    ch.onmessage = onEvent;
    return invoke<void>("download_ffmpeg_cmd", { onEvent: ch });
  },
  cancelFfmpegDownload: () => invoke<void>("cancel_ffmpeg_download"),
  inspectDroppedPaths: (paths: string[]) =>
    invoke<DroppedPathsDto>("inspect_dropped_paths", { paths }),
  importFolderSmart: (path: string) => invoke<SmartImportDto>("import_folder_smart", { path }),
  scanTifSequence: (folder: string, prefix?: string, outputDir?: string) =>
    invoke<ScanResultDto>("scan_tif_sequence", {
      folder,
      prefix: prefix?.trim() || null,
      outputDir: outputDir?.trim() || null,
    }),
  getFramePreviewBytes: async (filepath: string, maxW: number, maxH: number): Promise<Uint8Array> => {
    const res = await invoke<ArrayBuffer | number[]>("get_frame_preview", {
      filepath,
      maxW,
      maxH,
    });
    return res instanceof ArrayBuffer ? new Uint8Array(res) : new Uint8Array(res);
  },
  scanAviFile: (filepath: string, outputDir?: string) =>
    invoke<AviInfoDto>("scan_avi_file", {
      filepath,
      outputDir: outputDir?.trim() || null,
    }),
  listAviInFolder: (folder: string) => invoke<string[]>("list_avi_in_folder", { folder }),
  startTifExport: (jobs: TifExportJobPayload[], onEvent: (ev: ExportEvent) => void) => {
    const ch = new Channel<ExportEvent>();
    ch.onmessage = onEvent;
    return invoke<void>("start_tif_export", { jobs, onEvent: ch });
  },
  startMp4Export: (jobs: Mp4ExportJobPayload[], onEvent: (ev: ExportEvent) => void) => {
    const ch = new Channel<ExportEvent>();
    ch.onmessage = onEvent;
    return invoke<void>("start_mp4_export", { jobs, onEvent: ch });
  },
  cancelExport: () => invoke<void>("cancel_export"),
  openInExplorer: (target: string) => invoke<void>("open_in_explorer", { target }),
  playVideo: (path: string) => invoke<void>("play_video", { path }),
  exportLogFile: (path: string, content: string) =>
    invoke<void>("export_log_file", { path, content }),
};

export function createJpegObjectUrl(bytes: Uint8Array): string {
  const copy = new Uint8Array(bytes.byteLength);
  copy.set(bytes);
  return URL.createObjectURL(new Blob([copy], { type: "image/jpeg" }));
}

export class PreviewUrlCache {
  private map = new Map<string, string>();
  private readonly maxSize: number;

  constructor(maxSize = 24) {
    this.maxSize = maxSize;
  }

  get(key: string): string | undefined {
    const val = this.map.get(key);
    if (val !== undefined) {
      this.map.delete(key);
      this.map.set(key, val);
    }
    return val;
  }

  set(key: string, url: string) {
    const prev = this.map.get(key);
    if (prev && prev !== url) {
      URL.revokeObjectURL(prev);
    }
    this.map.delete(key);
    this.map.set(key, url);
    while (this.map.size > this.maxSize) {
      const oldestKey = this.map.keys().next().value;
      if (oldestKey === undefined) break;
      const oldestUrl = this.map.get(oldestKey);
      if (oldestUrl) URL.revokeObjectURL(oldestUrl);
      this.map.delete(oldestKey);
    }
  }

  deleteByPrefix(prefix: string) {
    for (const [k, url] of Array.from(this.map.entries())) {
      if (k.startsWith(prefix)) {
        URL.revokeObjectURL(url);
        this.map.delete(k);
      }
    }
  }

  clear() {
    for (const url of this.map.values()) {
      URL.revokeObjectURL(url);
    }
    this.map.clear();
  }
}
