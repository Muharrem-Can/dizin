import { useEffect, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { Download, FolderOpen, FolderSearch, Plus, RefreshCw, RotateCw, Trash2, Eraser } from "lucide-react";
import type { Profile, Settings } from "../lib/ipc-contract";
import { call, confirmDialog, errorText, pickDirectory } from "../lib/ipc";
import { basename, tildePath } from "../lib/text";
import { formatBytes, formatInt } from "../lib/format";
import { useT } from "../i18n";
import { isRemote } from "../lib/ipc";
import { RemoteSection } from "../components/RemoteSection";
import { checkForUpdate, getUpdateState, installUpdate, subscribeUpdate, type UpdateState } from "../lib/updater";
import { useAppStore } from "../stores/app";
import { useUiStore } from "../stores/ui";
import { Button, Dot, IconButton, Row, Section, Select, Spinner, Switch, cx } from "../components/ui";
import { ProgressBar } from "../components/ProgressBar";

const PROFILES: Array<Profile> = ["klasik", "ultralite", "lite", "plus"];

/** Ayarlar: kökler · AI profili · indeksleme · dil · hakkında (+ tanı). Değişiklikler anında kaydedilir. */
export function SettingsScreen() {
  const t = useT();
  const lang = useUiStore((s) => s.lang);
  const openFolder = useUiStore((s) => s.openFolder);
  const state = useAppStore((s) => s.state);
  const ai = useAppStore((s) => s.ai);
  const stats = useAppStore((s) => s.stats);
  const refresh = useAppStore((s) => s.refresh);
  const [upd, setUpd] = useState<UpdateState>(getUpdateState());
  useEffect(() => subscribeUpdate(setUpd), []);
  const updateHint =
    upd.kind === "available" ? t("update.availableHint", { v: upd.version })
    : upd.kind === "downloading" ? t("update.downloading", { p: upd.total ? Math.round((upd.received / upd.total) * 100) : 0 })
    : upd.kind === "ready" ? t("update.ready")
    : upd.kind === "none" ? t("update.none")
    : upd.kind === "error" ? t("update.error", { e: upd.message })
    : undefined;
  const cleanupDb = useAppStore((s) => s.cleanupDb);
  const cleaning = useAppStore((s) => s.indexing?.phase === "cleanup");
  const deletedRows = useAppStore((s) => s.stats?.files_by_status.find(([st]) => st === "deleted")?.[1] ?? 0);
  const removeRootStore = useAppStore((s) => s.removeRoot);
  const removingRootIds = useAppStore((s) => s.removingRootIds);
  const updateSettings = useAppStore((s) => s.updateSettings);
  const downloadModels = useAppStore((s) => s.downloadModels);
  const modelsProgress = useAppStore((s) => s.modelsProgress);
  const modelsDownloading = useAppStore((s) => s.modelsDownloading);
  const qc = useQueryClient();
  const [globs, setGlobs] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [diagOpen, setDiagOpen] = useState(false);

  useEffect(() => { setGlobs((state?.settings.extra_ignore_globs ?? []).join("\n")); }, [state?.settings.extra_ignore_globs]);

  if (!state) return <div className="flex flex-1 items-center justify-center"><Spinner /></div>;
  const s = state.settings;

  async function act(key: string, fn: () => Promise<unknown>) {
    setBusy(key);
    setErr(null);
    try { await fn(); } catch (e) { setErr(errorText(e)); } finally { setBusy(null); }
  }
  const addRoot = () => act("add", async () => {
    const path = await pickDirectory(t("settings.roots.add"));
    if (path) { await call("add_root", { path }); await refresh(); }
  });
  const removeRoot = (id: number, path: string) => act(`rm${id}`, async () => {
    if (!(await confirmDialog(t("common.confirmRemoveRoot", { name: basename(path) }), t("sidebar.remove")))) return;
    await removeRootStore(id);
    await refresh();
    await qc.invalidateQueries();
  });
  const saveGlobs = () => {
    const list = globs.split("\n").map((l) => l.trim()).filter(Boolean);
    if (list.join("\n") !== s.extra_ignore_globs.join("\n")) void updateSettings({ extra_ignore_globs: list });
  };

  const aiTone = ai.state === "ready" ? "ok" : ai.state === "starting" ? "warn" : ai.state === "error" ? "err" : "muted";
  const totalMb = state.models.reduce((a, m) => a + m.size_mb, 0);

  return (
    <section className="min-w-0 flex-1 overflow-y-auto">
      <div className="mx-auto max-w-[680px] px-6 py-5 narrow:px-4 narrow:py-4">
        <h1 className="font-display mb-5 text-[22px] font-semibold tracking-[-0.02em] text-ink narrow:text-[26px]">{t("settings.title")}</h1>
        {err && <p className="mb-4 rounded-[10px] border border-err/30 bg-err/10 px-3 py-2 text-[12px] text-err">{err}</p>}

        <Section
          title={t("settings.roots")}
          desc={t("settings.roots.desc")}
          actions={
            <>
              <Button size="sm" onClick={() => act("rescan", () => call("rescan", { root_id: null }))} disabled={!!busy || !state.roots.length}><RefreshCw size={12} />{t("settings.roots.rescanAll")}</Button>
              <Button size="sm" variant="primary" onClick={addRoot} disabled={busy === "add"}>{busy === "add" ? <Spinner className="text-accent-fg" /> : <Plus size={12} />}{t("settings.roots.add")}</Button>
            </>
          }
        >
          {state.roots.length === 0 && <p className="py-2 text-[12.5px] text-ink-3">{t("sidebar.noRoots")}</p>}
          {state.roots.map((r) => (
            <Row key={r.id} label={basename(r.path)} hint={removingRootIds.includes(r.id) ? t("sidebar.removing") : tildePath(r.path)}>
              <IconButton onClick={() => openFolder(r.id)} aria-label={t("sidebar.browse")} title={t("sidebar.browse")}><FolderOpen size={14} /></IconButton>
              <IconButton onClick={() => void call("reveal_file", { path: r.path })} aria-label={t("row.reveal")} title={t("row.reveal")}><FolderSearch size={14} /></IconButton>
              <IconButton onClick={() => act(`rs${r.id}`, () => call("rescan", { root_id: r.id }))} aria-label={t("sidebar.rescan")} title={t("sidebar.rescan")} disabled={!!busy || removingRootIds.includes(r.id)}><RotateCw size={14} /></IconButton>
              <IconButton onClick={() => removeRoot(r.id, r.path)} aria-label={t("sidebar.remove")} title={t("sidebar.remove")} disabled={!!busy || removingRootIds.includes(r.id)} className="hover:text-err"><Trash2 size={14} /></IconButton>
            </Row>
          ))}
        </Section>

        <Section title={t("settings.ai")} desc={t("settings.ai.desc")}>
          <Row label={t("settings.ai.profile")} hint={s.profile_override === "plus" || state.profile === "plus" ? t("settings.ai.reindex") : undefined}>
            <Select value={s.profile_override ?? "auto"} onChange={(e) => void updateSettings({ profile_override: e.target.value === "auto" ? null : (e.target.value as Profile) })} aria-label={t("settings.ai.profile")}>
              <option value="auto">{t("settings.ai.auto", { p: t(`profile.${state.profile_source === "auto" ? state.profile : "lite"}` as "profile.lite") })}</option>
              {PROFILES.map((p) => <option key={p} value={p}>{t(`profile.${p}` as "profile.lite")}</option>)}
            </Select>
          </Row>
          <Switch label={t("settings.ai.enabled")} checked={s.ai_enabled} onChange={(v) => void updateSettings({ ai_enabled: v })} />
          <Row label={t("settings.ai.intensity")} hint={t(`settings.ai.intensity.${s.ai_intensity}Hint` as "settings.ai.intensity.balancedHint")}>
            <Select value={s.ai_intensity} onChange={(e) => void updateSettings({ ai_intensity: e.target.value as Settings["ai_intensity"] })} aria-label={t("settings.ai.intensity")}>
              {(["low", "balanced", "high"] as const).map((v) => <option key={v} value={v}>{t(`settings.ai.intensity.${v}` as "settings.ai.intensity.low")}</option>)}
            </Select>
          </Row>
          <Switch label={t("settings.ai.idleOnly")} hint={t("settings.ai.idleOnlyHint")} checked={s.ai_only_when_idle} onChange={(v) => void updateSettings({ ai_only_when_idle: v })} />
          <Row label={t("settings.ai.state")}>
            <span className="inline-flex items-center gap-1.5"><Dot tone={aiTone} pulse={ai.state === "starting"} />{t(((ai.state === "off" || ai.state === "stopped") && s.ai_enabled && state.models_ready && state.profile !== "klasik" ? "status.ai.idle" : `status.ai.${ai.state}`) as "status.ai.ready")}{ai.message && <span className="text-ink-3">· {ai.message}</span>}</span>
            <Button size="sm" onClick={() => act("restart", () => call("ai_restart", {}))} disabled={busy === "restart"}><RotateCw size={12} />{t("settings.ai.restart")}</Button>
          </Row>
          <Row label={t("settings.ai.sidecar")}><span className={cx("inline-flex items-center gap-1.5", !state.sidecar_found && "text-err")}><Dot tone={state.sidecar_found ? "ok" : "err"} />{state.sidecar_found ? t("settings.ai.found") : t("settings.ai.notFound")}</span></Row>
          <Row label={t("settings.ai.pdfium")}><span className={cx("inline-flex items-center gap-1.5", !state.pdfium_found && "text-warn")}><Dot tone={state.pdfium_found ? "ok" : "warn"} />{state.pdfium_found ? t("settings.ai.found") : t("settings.ai.notFound")}</span></Row>
          <div className="py-2">
            <div className="mb-1.5 flex items-center justify-between">
              <span className="text-[13px] text-ink">{t("settings.ai.models")} <span className="text-ink-3">· {t(`profile.${state.profile === "klasik" ? "lite" : state.profile}` as "profile.lite")} · {formatBytes(totalMb * 1024 * 1024, lang)}</span></span>
              {!state.models_ready && (
                <Button size="sm" variant="primary" onClick={() => void downloadModels()} disabled={modelsDownloading}>
                  {modelsDownloading ? <Spinner className="text-accent-fg" /> : <Download size={12} />}
                  {modelsDownloading ? t("settings.ai.downloading") : t("settings.ai.download")}
                </Button>
              )}
            </div>
            <div className="overflow-x-auto"><table className="w-full min-w-[420px] text-[12px]">
              <tbody>
                {state.models.map((m) => {
                  const mp = modelsProgress[m.id];
                  const statusTone = m.status === "Ok" ? "ok" : m.status === "Missing" ? "muted" : "err";
                  return (
                    <tr key={m.id} className="border-t border-line-2">
                      <td className="py-1.5 pr-3 font-mono text-[11.5px] text-ink">{m.id}</td>
                      <td className="py-1.5 pr-3 text-ink-3">{t(`model.${m.role}` as "model.chat")}</td>
                      <td className="py-1.5 pr-3 tabular-nums text-ink-2">{formatBytes(m.size_mb * 1024 * 1024, lang)}</td>
                      <td className="py-1.5 text-right">
                        {mp && !mp.done && !mp.error ? (
                          <span className="inline-flex w-[130px] items-center gap-2"><ProgressBar value={mp.total ? mp.downloaded / mp.total : null} /><span className="w-9 text-right tabular-nums text-ink-3">{mp.total ? Math.round((mp.downloaded / mp.total) * 100) : 0}%</span></span>
                        ) : mp?.error ? (
                          <span className="text-err">{mp.error}</span>
                        ) : (
                          <span className="inline-flex items-center gap-1.5 text-ink-2"><Dot tone={statusTone} />{t(`model.${m.status}` as "model.Ok")}</span>
                        )}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table></div>
          </div>
        </Section>

        <Section title={t("settings.index")}>
          <Switch label={t("settings.index.watch")} hint={t("settings.index.watchHint")} checked={s.watch_enabled} onChange={(v) => void updateSettings({ watch_enabled: v })} />
          <Switch label={t("settings.index.battery")} hint={t("settings.index.batteryHint")} checked={s.battery_pause} onChange={(v) => void updateSettings({ battery_pause: v })} />
          <Switch
            label={t("settings.index.ocr")}
            hint={state.ocr_found ? t("settings.index.ocrHint") : t("settings.index.ocrMissing")}
            checked={s.ocr_enabled && state.ocr_found}
            disabled={!state.ocr_found}
            onChange={(v) => void updateSettings({ ocr_enabled: v })}
          />
          <div className="py-2">
            <div className="flex items-center justify-between gap-2">
              <label className="block text-[13px] text-ink" htmlFor="ignore-globs">{t("settings.index.ignore")}</label>
              <Button
                size="sm"
                variant="ghost"
                title={t("settings.index.ignoreResetHint")}
                disabled={!!busy || globs.split("\n").map((l) => l.trim()).filter(Boolean).join("\n") === state.default_ignore_globs.join("\n")}
                onClick={() => { setGlobs(state.default_ignore_globs.join("\n")); void updateSettings({ extra_ignore_globs: [...state.default_ignore_globs] }); }}
              >
                {t("settings.index.ignoreReset")}
              </Button>
            </div>
            <p className="mb-1.5 text-[11.5px] text-ink-3">{t("settings.index.ignoreHint")}</p>
            <textarea
              id="ignore-globs"
              value={globs}
              onChange={(e) => setGlobs(e.target.value)}
              onBlur={saveGlobs}
              rows={8}
              spellCheck={false}
              className="w-full resize-y rounded-[10px] border border-line bg-surface-2 px-3 py-2 font-mono text-[12px] text-ink focus:border-accent/60 narrow:text-[13px]"
              placeholder="**/node_modules/**"
            />
          </div>
        </Section>

        <Section title={t("settings.lang")}>
          <Row label={t("settings.lang")}>
            <Select value={s.language} onChange={(e) => void updateSettings({ language: e.target.value as "tr" | "en" })} aria-label={t("settings.lang")}>
              <option value="tr">{t("settings.lang.tr")}</option>
              <option value="en">{t("settings.lang.en")}</option>
            </Select>
          </Row>
        </Section>

        {!isRemote && <RemoteSection />}

        <Section title={t("settings.about")}>
          <Row label={t("settings.about.version")} hint={updateHint}>
            <span className="font-mono">{state.version}</span>
            {upd.kind === "available" || upd.kind === "ready" ? (
              <Button size="sm" variant="primary" onClick={() => void installUpdate()}><Download size={12} />{t("update.install")}</Button>
            ) : (
              <Button size="sm" onClick={() => void checkForUpdate()} disabled={upd.kind === "checking" || upd.kind === "downloading"}>
                {upd.kind === "checking" || upd.kind === "downloading" ? <Spinner /> : <RefreshCw size={12} />}{t("update.check")}
              </Button>
            )}
          </Row>
          <Row label={t("settings.about.files")}>{formatInt(stats?.files_total ?? 0, lang)} · {formatBytes(stats?.total_bytes ?? 0, lang)}</Row>
          <Row label={t("settings.about.embeddings")}>{formatInt(stats?.embeddings ?? 0, lang)}</Row>
          <Row label={t("settings.about.labels")}>{formatInt(stats?.labels ?? 0, lang)}</Row>
          <Row label={t("settings.about.db")} hint={deletedRows > 0 ? t("settings.about.dbHint", { n: formatInt(deletedRows, lang) }) : t("settings.about.dbClean")}>
            <span className="tabular-nums">{formatBytes(stats?.db_bytes ?? 0, lang)}</span>
            <Button size="sm" onClick={() => void cleanupDb()} disabled={cleaning || !!busy} title={t("settings.about.cleanupHint")}>
              {cleaning ? <Spinner /> : <Eraser size={12} />}{cleaning ? t("settings.about.cleaning") : t("settings.about.cleanup")}
            </Button>
          </Row>
          <div className="py-2">
            <div className="flex items-center justify-between gap-3 narrow:flex-col narrow:items-stretch">
              <span>
                <span className="block text-[13px] text-ink">{t("settings.about.diag")}</span>
                <span className="block text-[11.5px] text-ink-3">{t("settings.about.diagDesc")}</span>
              </span>
              <span className="flex gap-1.5">
                <Button size="sm" onClick={() => act("restart2", () => call("ai_restart", {}))} disabled={busy === "restart2"}><RotateCw size={12} />{t("settings.ai.restart")}</Button>
                <Button size="sm" onClick={() => { setDiagOpen(true); void refresh(); }}><RefreshCw size={12} />{t("settings.about.diagState")}</Button>
              </span>
            </div>
            {diagOpen && (
              <pre className="mt-2 max-h-[320px] overflow-auto rounded-[10px] border border-line-2 bg-surface-2 p-3 font-mono text-[11px] leading-snug text-ink-2 select-text">
                {JSON.stringify(state, null, 2)}
              </pre>
            )}
          </div>
        </Section>
      </div>
    </section>
  );
}
