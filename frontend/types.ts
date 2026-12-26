export type AppMode = "tif" | "mp4";
export type Mp4Mode = "visual_lossless" | "math_lossless" | "remux_copy";
export type Mp4Preset = "fast" | "medium" | "slow";
export type LogFilter = "all" | "warn" | "error";

export interface AppConfig {
  input_folder: string;
  output_folder: string;
  batch_root: string;
  batch_output_dir: string;
  fps: number;
  codec: string;
  resize_to_first: boolean;
  verify_output: boolean;
  dark_mode: boolean;
  ffmpeg_path: string;
  auto_export_mp4: boolean;
  mp4_mode: Mp4Mode;
  mp4_preset: Mp4Preset;
  mp4_faststart: boolean;
  mp4_keep_audio: boolean;
  mp4_keep_source_avi: boolean;
  mp4_output_dir: string;
}

export interface FrameItem {
  filename: string;
  index: number;
  filepath: string;
}

export interface MissingGap {
  pos: number;
  missing: number;
  prev_index: number;
  next_index: number;
}

export interface ScanResultDto {
  input_folder: string;
  folder_name: string;
  prefix: string;
  detected_prefixes: [string, number][];
  frames: FrameItem[];
  start_index: number;
  end_index: number;
  missing_indices_count: number;
  missing_gaps: MissingGap[];
  width: number;
  height: number;
  suggested_output: string;
}

export interface ConversionResult {
  output_video: string;
  codec_used: string;
  total_matched: number;
  added_frames: number;
  skipped_frames: number;
  width: number;
  height: number;
  fps: number;
  duration_seconds: number;
  file_size_bytes: number;
  verified: boolean;
  verified_frame_count: number | null;
  output_mp4: string | null;
  mp4_size_bytes: number | null;
}

export interface AviInfo {
  frame_count: number;
  width: number;
  height: number;
  fps: number;
  codec: string;
  has_audio: boolean;
  file_size_bytes: number;
}

export interface AviInfoDto {
  info: AviInfo;
  remux_safe: boolean;
  raw_uncompressed: boolean;
  suggested_mp4: string;
}

export interface Mp4Result {
  input_avi: string;
  output_mp4: string;
  mode: Mp4Mode;
  source_codec: string;
  width: number;
  height: number;
  frame_count: number;
  source_size_bytes: number;
  output_size_bytes: number;
}

export interface FfmpegProbeDto {
  ok: boolean;
  path: string | null;
  version: string | null;
  error: string | null;
}

export type FfmpegDownloadEvent =
  | {
      event: "progress";
      data: {
        stage: string;
        downloaded_bytes: number;
        total_bytes: number;
        percent: number;
        speed_bps: number;
        source: string;
      };
    }
  | { event: "finished"; data: { path: string; version: string } }
  | { event: "error"; data: { message: string } }
  | { event: "cancelled"; data: { message: string } };

export interface FfmpegDownloadState {
  active: boolean;
  stage: string;
  downloadedBytes: number;
  totalBytes: number;
  percent: number;
  speedBps: number;
  source: string;
  error: string | null;
}

export interface DroppedPathsDto {
  avi_files: string[];
  directories: string[];
}

export interface SmartImportDto {
  kind: "single" | "batch" | "empty";
  folders: string[];
}

export type JobStatusState = "idle" | "queued" | "running" | "done" | "failed" | "cancelled";

export interface TifQueueItem {
  id: string;
  folderPath: string;
  folderName: string;
  prefix: string;
  outputVideo: string;
  fpsText: string;
  codec: string;
  resizeToFirst: boolean;
  verifyOutput: boolean;
  alsoExportMp4: boolean;
  mp4Mode: Mp4Mode;
  mp4Preset: Mp4Preset;
  mp4Faststart: boolean;
  checked: boolean;
  scan: ScanResultDto | null;
  scanning: boolean;
  scanError: string | null;
  status: JobStatusState;
  progress: number;
  errorMsg: string | null;
  result: ConversionResult | null;
  thumbUrl: string | null;
}

export interface Mp4QueueItem {
  id: string;
  inputPath: string;
  fileName: string;
  outputMp4: string;
  mode: Mp4Mode;
  preset: Mp4Preset;
  faststart: boolean;
  keepAudio: boolean;
  keepSourceAvi: boolean;
  checked: boolean;
  info: AviInfoDto | null;
  scanning: boolean;
  scanError: string | null;
  status: JobStatusState;
  progress: number;
  errorMsg: string | null;
  result: Mp4Result | null;
}

export interface LogEntry {
  id: number;
  time: string;
  level: "INFO" | "WARN" | "ERROR" | "SUCCESS";
  message: string;
}

export interface OutcomeSummary {
  succeeded: number;
  failed: number;
  totalJobs: number;
  lastVideo: string;
  lastDir: string;
  detail: string;
}

export interface ShortcutRow {
  icon: "open" | "export" | "settings" | "play" | "step" | "close";
  label: string;
  keys: string[];
  sep?: string;
}

export interface DialogState {
  kind: "info" | "warn" | "error" | "confirm_exit" | "shortcuts";
  title: string;
  message: string;
  shortcuts?: ShortcutRow[];
}

export type ExportEvent =
  | { event: "log"; data: { time: string; level: string; message: string } }
  | {
      event: "item_status";
      data: {
        item_id: string;
        status: JobStatusState;
        progress: number;
        error: string | null;
        tif_result: ConversionResult | null;
        mp4_result: Mp4Result | null;
      };
    }
  | {
      event: "progress";
      data: {
        item_id: string;
        job_index: number;
        total_jobs: number;
        current: number;
        total: number;
        percent: number;
        label: string;
        eta_text: string;
        elapsed_text: string;
      };
    }
  | {
      event: "finished";
      data: {
        succeeded: number;
        failed: number;
        total_jobs: number;
        last_video: string;
        last_dir: string;
        detail: string;
      };
    }
  | { event: "cancelled"; data: { message: string } };

export const ALL_PREFIX_TOKEN = "__ALL__";
export const ALL_PREFIX_LABEL = "全部 .tif/.tiff 文件（不限前缀）";

export const CODEC_OPTIONS = [
  { label: "自动推荐 (MJPG)", value: "AUTO" },
  { label: "MJPG", value: "MJPG" },
  { label: "DIVX（需 ffmpeg）", value: "DIVX" },
  { label: "IYUV（无压缩）", value: "IYUV" },
  { label: "XVID（需 ffmpeg）", value: "XVID" },
] as const;

export const MP4_MODE_OPTIONS: {
  value: Mp4Mode;
  label: string;
  short: string;
  hint: string;
  detail: string;
}[] = [
  {
    value: "visual_lossless",
    label: "视觉无损（推荐）",
    short: "视觉无损",
    hint: "画质几乎无损，全平台兼容",
    detail: "H.264 CRF 17 (yuv420p)，肉眼几乎无损，PPT / 微信 / 浏览器全兼容。",
  },
  {
    value: "math_lossless",
    label: "数学无损（存档）",
    short: "数学无损",
    hint: "100% 无损，建议 VLC / PotPlayer",
    detail: "H.264 CRF 0，像素级 100% 数学无损存档；建议用 VLC / PotPlayer 播放。",
  },
  {
    value: "remux_copy",
    label: "极速封装（不重编码）",
    short: "极速封装",
    hint: "秒级完成，仅限 H.264 / DIVX / XVID",
    detail: "仅更换 MP4 容器 (-c copy)，秒级完成；仅推荐 H.264 / DIVX / XVID 源。",
  },
];

export const MP4_PRESET_OPTIONS: { value: Mp4Preset; label: string }[] = [
  { value: "fast", label: "快速" },
  { value: "medium", label: "均衡" },
  { value: "slow", label: "高压缩" },
];

export function formatFps(fps: number): string {
  return Number.isInteger(fps) ? String(fps) : String(fps);
}

export function parseFps(raw: string): { value: number | null; error: string | null } {
  const n = Number(raw.trim());
  if (!raw.trim() || !Number.isFinite(n)) {
    return { value: null, error: "帧率必须是有效数字，例如 30" };
  }
  if (n <= 0 || n > 1000) {
    return { value: null, error: "帧率必须在 (0, 1000] 范围内" };
  }
  return { value: n, error: null };
}

export function isCodecRemuxSafe(codec: string): boolean {
  const c = codec.trim().toUpperCase();
  return [
    "H264",
    "AVC1",
    "X264",
    "HEVC",
    "H265",
    "HVC1",
    "DIVX",
    "DX50",
    "XVID",
    "MP4V",
    "FMP4",
    "MPEG4",
  ].includes(c);
}

export function baseName(fullPath: string): string {
  const parts = fullPath.split(/[\\/]/);
  return parts[parts.length - 1] || fullPath;
}

export function dirName(fullPath: string): string {
  const idx = Math.max(fullPath.lastIndexOf("\\"), fullPath.lastIndexOf("/"));
  return idx > 0 ? fullPath.slice(0, idx) : "";
}

export function joinDirAndFile(dir: string, file: string): string {
  if (!dir) return file;
  const sep = dir.includes("\\") ? "\\" : "/";
  return dir.endsWith("\\") || dir.endsWith("/") ? `${dir}${file}` : `${dir}${sep}${file}`;
}

export function formatBytes(bytes: number): string {
  if (bytes <= 0) return "0 MB";
  const mb = bytes / (1024 * 1024);
  if (mb >= 1) return `${mb.toFixed(2)} MB`;
  return `${(bytes / 1024).toFixed(0)} KB`;
}
