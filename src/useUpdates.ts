import { onMounted, onUnmounted, reactive, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { version } from "../package.json";

type Release = { version: string; notes: string | null };
type Progress = { received: number; total: number | null };
type Phase =
  | "idle"
  | "checking"
  | "available"
  | "current"
  | "downloading"
  | "ready"
  | "installing";
const run = <T>(action: string) => invoke<T>("update_app", { action });

export function useUpdates(
  enabled: boolean,
  confirm: (title: string, message: string, ok: string) => Promise<boolean>,
) {
  const state = reactive({
    version,
    phase: "idle" as Phase,
    release: null as Release | null,
    automatic: localStorage.getItem("furthermail-auto-check") !== "false",
    preload: localStorage.getItem("furthermail-auto-download") === "true",
    error: "",
    progress: { received: 0, total: null } as Progress,
  });
  watch(
    () => state.automatic,
    (value) => localStorage.setItem("furthermail-auto-check", String(value)),
  );
  watch(
    () => state.preload,
    (value) => localStorage.setItem("furthermail-auto-download", String(value)),
  );

  async function check(startup = false) {
    if (["checking", "downloading", "installing"].includes(state.phase)) return;
    state.phase = "checking";
    state.error = "";
    state.release = null;
    try {
      state.release = await run<Release | null>("check");
      state.phase = state.release ? "available" : "current";
      if (startup && state.preload && state.release) await download();
    } catch (e) {
      state.phase = "idle";
      state.error = String(e);
    }
  }
  async function download() {
    if (state.phase !== "available") return;
    state.phase = "downloading";
    state.error = "";
    state.progress = { received: 0, total: null };
    try {
      state.phase = (await run<boolean>("download")) ? "ready" : "available";
    } catch (e) {
      state.phase = "available";
      state.error = String(e);
    }
  }
  async function cancel() {
    try {
      await run("cancel");
    } catch (e) {
      state.error = String(e);
    }
  }
  async function install() {
    if (state.phase !== "ready" || !state.release) return;
    if (
      !(await confirm(
        "安装 FurtherMail " + state.release.version + "？",
        "安装会关闭应用。请先保存并关闭所有写信窗口。新版首次启动时会在数据目录中备份原数据库。",
        "安装并重启",
      ))
    )
      return;
    state.error = "";
    state.phase = "installing";
    try {
      await run("install");
    } catch (e) {
      state.phase = "ready";
      state.error = String(e);
    }
  }
  let stop: (() => void) | undefined;
  if (enabled) {
    onMounted(async () => {
      stop = await listen<Progress>("update-progress", (e) => {
        state.progress = e.payload;
      });
      if (state.automatic) void check(true);
    });
    onUnmounted(() => stop?.());
  }
  return Object.assign(state, { check, download, cancel, install });
}
