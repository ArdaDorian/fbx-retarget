import { Channel, invoke } from "@tauri-apps/api/core";

export type RootMotion = "horizontal" | "full" | "in-place";
export type OnExisting = "skip" | "keep-both" | "replace";

export type SourceFile = { path: string; relative: string };
export type Found = {
  files: SourceFile[];
  ignored: number;
  problems: string[];
};
export type TargetInfo = { name: string; profile: string };
export type Remembered = {
  target: TargetInfo | null;
  output: string | null;
  root_motion: RootMotion;
  problem: string | null;
};

export type Outcome =
  | {
      status: "converted";
      output: string;
      take: string;
      foot: { cm: number; frame: number } | null;
      warnings: string[];
    }
  | { status: "skipped" }
  | { status: "failed"; reason: string }
  | { status: "cancelled" };

export type Progress =
  | { kind: "started"; index: number }
  | { kind: "finished"; index: number; outcome: Outcome };

export const loadSettings = () => invoke<Remembered>("load_settings");
export const setTarget = (path: string) =>
  invoke<TargetInfo>("set_target", { path });
export const setOutput = (path: string) => invoke("set_output", { path });
export const setRootMotion = (mode: RootMotion) =>
  invoke("set_root_motion", { mode });
export const collect = (paths: string[], output: string | null) =>
  invoke<Found>("collect", { paths, output });
export const check = (files: SourceFile[], output: string) =>
  invoke<boolean[]>("check", { files, output });
export const cancel = () => invoke("cancel");
export const openOutput = () => invoke("open_output");
export const report = (entries: { name: string; outcome: Outcome }[]) =>
  invoke<string>("report", { entries });

export function convert(
  options: {
    files: SourceFile[];
    indices: number[];
    output: string;
    rootMotion: RootMotion;
    existing: OnExisting;
  },
  onProgress: (progress: Progress) => void,
) {
  const progress = new Channel<Progress>(onProgress);
  return invoke<Outcome[]>("convert", { ...options, progress });
}
