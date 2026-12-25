import { useEffect, type ReactNode } from "react";
import { Controller, useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { FolderOpen, Loader2, Save } from "lucide-react";
import { PageHeader } from "@/components/PageHeader";
import { Button, Field, Input, Select, Switch } from "@/components/ui/primitives";
import { canPickFolder, isAndroid, pickFolder } from "@/lib/ipc";
import { SettingsSchema, type Settings } from "@/lib/schemas";
import { api } from "@/services/api";
import { errorText, useUi } from "@/stores/ui";

function NumberInput({ value, onChange, min, max, id }: { value: number; onChange: (n: number) => void; min: number; max: number; id: string }) {
  return <Input id={id} type="number" min={min} max={max} value={value} onChange={(e) => onChange(Number(e.target.value))} inputMode="numeric" className="num w-24 text-right" />;
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="mb-10 md:grid md:grid-cols-[180px_minmax(0,1fr)] md:gap-x-8">
      <h2 className="mb-3 text-base font-semibold md:border-t md:border-line md:pt-4">{title}</h2>
      <div className="border-b border-line">{children}</div>
    </section>
  );
}

export function SettingsView() {
  const qc = useQueryClient();
  const toast = useUi((s) => s.toast);
  const q = useQuery({ queryKey: ["settings"], queryFn: api.getSettings });
  const form = useForm<Settings>({ resolver: zodResolver(SettingsSchema), values: q.data });
  const { control, register, handleSubmit, formState, reset, setValue } = form;

  useEffect(() => {
    if (q.data) reset(q.data);
  }, [q.data, reset]);

  const save = handleSubmit(async (s) => {
    try {
      const saved = await api.saveSettings({ ...s, ytdlpPath: s.ytdlpPath || null, ffmpegPath: s.ffmpegPath || null });
      qc.setQueryData(["settings"], saved);
      reset(saved);
      toast({ kind: "success", title: "Settings saved" });
    } catch (e) {
      toast({ kind: "error", title: "Could not save settings", body: errorText(e) });
    }
  });

  if (!q.data) return <p className="text-muted">{q.isError ? errorText(q.error) : "Loading settings…"}</p>;

  const num = (name: keyof Settings, min: number, max: number) => (
    <Controller control={control} name={name} render={({ field }) => <NumberInput id={name} value={Number(field.value)} onChange={field.onChange} min={min} max={max} />} />
  );
  const sw = (name: keyof Settings, label: string) => (
    <Controller control={control} name={name} render={({ field }) => <Switch id={name} label={label} checked={Boolean(field.value)} onChange={field.onChange} />} />
  );

  return (
    <form onSubmit={(e) => void save(e)}>
      <PageHeader
        title="Settings"
        sticky
        actions={
          <Button type="submit" variant="primary" disabled={!formState.isDirty || formState.isSubmitting}>
            {formState.isSubmitting ? <Loader2 size={16} className="animate-spin" /> : <Save size={16} />} Save changes
          </Button>
        }
      />
      {Object.keys(formState.errors).length > 0 && (
        <div className="mb-6 rounded-lg bg-bad-soft p-4 text-bad" role="alert">
          {Object.entries(formState.errors).map(([k, v]) => (
            <p key={k}>
              {k}: {v?.message ?? "invalid"}
            </p>
          ))}
        </div>
      )}

      <Section title="General">
        <Field
          label="Download folder"
          hint={isAndroid ? "Use a folder inside Download or Documents: Android does not let apps save elsewhere." : "New downloads are saved here unless you pick another folder."}
          htmlFor="downloadDir"
          stack
        >
          <Input id="downloadDir" {...register("downloadDir")} className="md:w-[300px]" />
          {canPickFolder && (
            <Button
              type="button"
              size="icon"
              variant="secondary"
              aria-label="Browse"
              className="md:h-11 md:w-11"
              onClick={async () => {
                const p = await pickFolder(form.getValues("downloadDir"));
                if (p) setValue("downloadDir", p, { shouldDirty: true });
              }}
            >
              <FolderOpen size={15} />
            </Button>
          )}
        </Field>
        <Field label="Simultaneous downloads" hint="How many downloads run at the same time; the rest wait in the queue." htmlFor="maxConcurrentDownloads">
          {num("maxConcurrentDownloads", 1, 20)}
        </Field>
        <Field label="Notifications" hint="Notify when a download completes or fails.">
          {sw("notifications", "Notifications")}
        </Field>
        <Field label="Resume after restart" hint="Automatically continue downloads that were interrupted when the app closed.">
          {sw("autoResumeOnStart", "Resume after restart")}
        </Field>
        <Field label="Theme" hint="Light is easier to read outdoors." htmlFor="theme">
          <Select id="theme" {...register("theme")} className="w-44">
            <option value="dark">Dark</option>
            <option value="light">Light</option>
            {/* on Android the page always sees the dark theme of the app */}
            {!isAndroid && <option value="system">Like the system</option>}
          </Select>
        </Field>
      </Section>

      <Section title="Video">
        {/* Android only runs the tools that come with the app */}
        {!isAndroid && (
          <>
            <Field label="yt-dlp path" hint="Leave empty to use the bundled copy or the one on PATH." htmlFor="ytdlpPath" stack>
              <Input id="ytdlpPath" {...register("ytdlpPath", { setValueAs: (v: string) => (v ? v : null) })} placeholder="auto" className="md:w-[300px]" />
            </Field>
            <Field label="FFmpeg path" hint="Used to merge audio/video and remux HLS without re-encoding." htmlFor="ffmpegPath" stack>
              <Input id="ffmpegPath" {...register("ffmpegPath", { setValueAs: (v: string) => (v ? v : null) })} placeholder="auto" className="md:w-[300px]" />
            </Field>
          </>
        )}
        <Field label="Concurrent fragments" hint="Parallel fragment downloads for HLS / DASH streams." htmlFor="concurrentFragments">
          {num("concurrentFragments", 1, 16)}
        </Field>
      </Section>
      <Section title="Engine">
        <Field label="Optimization profile" hint="Balanced: adaptive 2+ connections. Max speed: adaptive starting at 4. Gentle: fixed 2 connections." htmlFor="profile">
          <Select id="profile" {...register("profile")} className="w-44">
            <option value="balanced">Balanced</option>
            <option value="max_speed">Max speed</option>
            <option value="gentle">Gentle</option>
          </Select>
        </Field>
        <Field label="Connections per download" hint="Upper bound for the adaptive controller." htmlFor="maxConnectionsPerDownload">
          {num("maxConnectionsPerDownload", 1, 64)}
        </Field>
        <Field label="Connections per server" hint="Shared by all downloads from the same host." htmlFor="maxConnectionsPerHost">
          {num("maxConnectionsPerHost", 1, 64)}
        </Field>
        <Field label="Connections overall" htmlFor="maxConnectionsGlobal">
          {num("maxConnectionsGlobal", 1, 256)}
        </Field>
        <Field label="Write buffer (KB)" hint="Bytes collected per connection before each disk write." htmlFor="writeBufferKb">
          {num("writeBufferKb", 16, 8192)}
        </Field>
        <Field label="Retry attempts" hint="Consecutive failures without progress before a download is marked failed." htmlFor="retryMaxAttempts">
          {num("retryMaxAttempts", 0, 50)}
        </Field>
        <Field label="Verify SHA-256" hint="Hash every finished file (costs a full read of the file).">
          {sw("verifySha256", "Verify SHA-256")}
        </Field>
      </Section>

      <Section title="Security">
        <Field label="Allow local network targets" hint="Off by default. When off, VELOCITY refuses URLs, redirects and DNS answers that point at localhost, your LAN or cloud metadata addresses.">
          {sw("allowPrivateNetwork", "Allow local network targets")}
        </Field>
      </Section>
    </form>
  );
}
