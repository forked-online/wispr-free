import type { ReactNode } from "react";
import { useAction, type Download } from "./actions";
import type { ModelKind } from "./api";
import { downloadText, modelInfo, READ_ALOUD_HOW, speedText } from "./copy";
import { activeModel, needsBatteryHelp, type Setup } from "./setup";
import { HowTo, Icon, Notice, Title } from "./ui";
import { defaultSpeaker, useSpeakers, useTtsSettings } from "./Voices";

interface RowProps {
  name: string;
  ok: boolean;
  text: string;
  children?: ReactNode;
}

function Row({ name, ok, text, children }: RowProps) {
  return (
    <li className="row" data-ok={ok}>
      <span className="mark"><Icon name={ok ? "check" : "alert"} /></span>
      <div>
        <h2>{name}</h2>
        <p>{text}</p>
        {!ok && <div className="fixes">{children}</div>}
      </div>
    </li>
  );
}

interface Props {
  setup: Setup;
  download: Download;
  refresh: () => Promise<void>;
  onOpenModels: (kind: ModelKind) => void;
  onOpenAi: () => void;
  onOpenLicenses: () => void;
}

export function Home({ setup, download, refresh, onOpenModels, onOpenAi, onOpenLicenses }: Props) {
  const { status, models } = setup;
  const action = useAction(refresh);
  const active = activeModel(models);
  const voice = activeModel(models, "tts");
  const { settings } = useTtsSettings();
  const speakers = useSpeakers(voice?.id);
  // "Kokoro · Heart · 1.25×"; the parts not read yet are left out.
  const reading = voice && [
    modelInfo(voice).name,
    settings && defaultSpeaker(speakers, settings, voice.id)?.name,
    settings && speedText(settings.speed),
  ].filter(Boolean).join(" · ");
  const hasVoice = models.some((model) => model.kind === "tts" && model.state !== "notDownloaded");
  const serviceOn = status.accessibilityEnabled;
  const microphoneOn = status.microphone === "granted";
  const vivo = needsBatteryHelp(status);

  const missing = [
    !serviceOn && "The service is off",
    !microphoneOn && "The microphone is off",
    !active && "No speech model yet",
  ].filter((problem) => problem !== false);
  const headline = missing.length > 1 ? `${missing.length} things to fix` : missing[0] ?? "Ready to talk";

  const downloading = models.find((model) => model.id === download.running?.id);
  const finished = models.find((model) => model.id === download.result?.id);
  const percent = download.running ? Math.floor((download.running.doneBytes / download.running.totalBytes) * 100) : 0;

  return (
    <main className="page">
      <p className="logo">wispr<span>free</span></p>
      <section className="hero" data-ready={missing.length === 0} role="status">
        <Title>{headline}</Title>
        <p>{missing.length === 0 ? "Tap a text box in another app. Your voice stays on your phone." : "Fix what’s marked below, then you can dictate again."}</p>
        <span className="bubble" aria-hidden="true"><Icon name="mic" /></span>
      </section>

      <Notice>{action.problem}</Notice>
      <Notice>{finished && download.result && downloadText(download.result.outcome, finished, activeModel(models, finished.kind), status.freeBytes)}</Notice>
      {downloading && <p className="notice">Downloading {modelInfo(downloading).name}: {percent}%</p>}

      <ul className="rows">
        {/* Home only opens after the setup, so a service that is off now was on before. */}
        <Row name="Service" ok={serviceOn} text={serviceOn
          ? "On. The round button shows up next to text boxes."
          : `Turn on “Wispr Free dictation” in your Accessibility settings.${vivo ? " Your phone may have switched it off by itself." : ""}`}>
          <button type="button" className="btn go" onClick={action.openAccessibility}>Turn on the service</button>
        </Row>
        <Row name="Microphone" ok={microphoneOn} text={microphoneOn
          ? "Allowed. It listens only while you dictate."
          : status.microphone === "denied"
            ? "If your phone doesn’t ask, open the app settings and allow it under Permissions."
            : "Wispr Free needs it to hear you."}>
          <button type="button" className="btn go" disabled={action.busy} onClick={action.askForMicrophone}>Allow microphone</button>
          {status.microphone === "denied" && <button type="button" className="btn" onClick={action.openAppInfo}>Open app settings</button>}
        </Row>
        <Row name="Speech model" ok={active !== undefined} text={active
          ? `${modelInfo(active).name} (${modelInfo(active).exactName})`
          : "A speech model turns your voice into text. Download one to start."}>
          <button type="button" className="btn go" onClick={() => onOpenModels("stt")}>Choose a model</button>
        </Row>
        {vivo && (
          <Row name="Battery" ok={status.batteryUnrestricted} text={status.batteryUnrestricted
            ? "Wispr Free may run in the background."
            : "Your phone may stop Wispr Free to save power. Let it run without limits."}>
            <button type="button" className="btn" onClick={action.openBattery}>Open battery settings</button>
          </Row>
        )}
      </ul>
      {active && <button type="button" className="btn" onClick={() => onOpenModels("stt")}>See all models</button>}

      {/* Optional, so a missing voice is never one of the things to fix. */}
      <section className="card read-aloud" aria-labelledby="read-aloud-title">
        <h2 id="read-aloud-title">Read aloud</h2>
        <p>{reading ? reading
          : hasVoice ? "No voice in use. Choose one of those on your phone." : "No voice downloaded yet."}</p>
        <p className="fine">{READ_ALOUD_HOW}</p>
        <button type="button" className="btn" onClick={() => onOpenModels("tts")}>Choose a voice</button>
      </section>

      <section className="section">
        <h2>How to use it</h2>
        <HowTo />
      </section>
      <button type="button" className="btn" onClick={onOpenAi}>AI writing</button>
      <button type="button" className="btn" onClick={onOpenLicenses}>Licenses</button>
    </main>
  );
}
