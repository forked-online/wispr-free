import { useCallback, useEffect, useRef, useState } from "react";
import { useAction } from "./actions";
import {
  activateModel, ttsModelSpeakers, ttsPreviewPlay, ttsPreviewStop, ttsSettings, updateTtsSettings,
  type ModelView, type SpeakerInfo, type TtsSettings, type TtsSettingsPatch,
} from "./api";
import { FORMATTING_HELP, modelInfo, PREVIEW_PROBLEM, speakerText, speedText } from "./copy";
import { Notice } from "./ui";

/** The same steps as SPEEDS in TtsController.kt. */
const SPEEDS = [1, 1.25, 1.5, 1.75, 2];

export type ChangeSettings = (patch: TtsSettingsPatch) => Promise<void>;

/**
 * The reading settings; null until read. The hold menu and the player write them too, so they are
 * read again when the user comes back, and a change names only what it changes.
 */
export function useTtsSettings(): { settings: TtsSettings | null; change: ChangeSettings } {
  const [settings, setSettings] = useState<TtsSettings | null>(null);
  // One at a time, so that the answers come in order and the last one is what is saved.
  const queue = useRef<Promise<void>>(Promise.resolve());

  const enqueue = useCallback((task: () => Promise<void>) => {
    const done = queue.current.then(task);
    queue.current = done.catch(() => undefined); // the caller of `enqueue` gets the error
    return done;
  }, []);

  useEffect(() => {
    const read = () => {
      if (document.hidden) return;
      enqueue(async () => setSettings(await ttsSettings())).catch(console.error);
    };
    read();
    document.addEventListener("visibilitychange", read);
    return () => document.removeEventListener("visibilitychange", read);
  }, [enqueue]);

  const change = useCallback<ChangeSettings>((patch) =>
    enqueue(async () => setSettings(await updateTtsSettings(patch))), [enqueue]);
  return { settings, change };
}

/** Empty until read, and for a voice that can't be read. */
export function useSpeakers(modelId: string | undefined): SpeakerInfo[] {
  const [found, setFound] = useState<{ modelId: string; speakers: SpeakerInfo[] } | null>(null);
  useEffect(() => {
    if (modelId === undefined) return;
    let open = true;
    ttsModelSpeakers(modelId)
      .then((speakers) => { if (open) setFound({ modelId, speakers }); })
      .catch(console.error);
    return () => { open = false; };
  }, [modelId]);
  return found !== null && found.modelId === modelId ? found.speakers : [];
}

/** The speaker a voice reads with. The engine uses its last one for a saved number that is too high. */
export const defaultSpeaker = (speakers: SpeakerInfo[], settings: TtsSettings, modelId: string): SpeakerInfo | undefined =>
  speakers[Math.min(settings.speakers[modelId] ?? 0, speakers.length - 1)];

interface Playing {
  modelId: string;
  speakerId: number;
  phase: "loading" | "playing";
}

/** One preview at a time. It ends when the screen closes or the app is left. */
export function usePreview() {
  const [playing, setPlaying] = useState<Playing | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const turn = useRef(0);
  const busy = useRef(false);

  const stop = useCallback(() => {
    if (!busy.current) return;
    busy.current = false;
    turn.current++;
    setPlaying(null);
    ttsPreviewStop().catch(console.error);
  }, []);

  useEffect(() => {
    const onHide = () => { if (document.hidden) stop(); };
    document.addEventListener("visibilitychange", onHide);
    return () => {
      document.removeEventListener("visibilitychange", onHide);
      stop();
    };
  }, [stop]);

  async function play(modelId: string, speakerId: number, speed: number) {
    const mine = ++turn.current;
    busy.current = true;
    setFailed(null);
    setPlaying({ modelId, speakerId, phase: "loading" });
    let ok = true;
    try {
      await ttsPreviewPlay(modelId, speakerId, speed, () => {
        if (mine === turn.current) setPlaying({ modelId, speakerId, phase: "playing" });
      });
    } catch (reason: unknown) {
      console.error(reason);
      ok = false;
    }
    if (mine !== turn.current) return;
    busy.current = false;
    setPlaying(null);
    if (!ok) setFailed(modelId);
  }

  /** `failed` is the voice whose last preview didn't play. */
  return { playing, failed, play, stop };
}

type Preview = ReturnType<typeof usePreview>;

export function ReadingSettings({ settings, change }: { settings: TtsSettings; change: ChangeSettings }) {
  const action = useAction(async () => undefined);
  const save = (patch: TtsSettingsPatch) => void action.run(() => change(patch));
  return (
    <section className="card reading-settings" aria-labelledby="reading-settings-title">
      <h2 id="reading-settings-title">Reading settings</h2>
      <h3 id="reading-speed">Speed</h3>
      <div className="chips" role="group" aria-labelledby="reading-speed">
        {SPEEDS.map((speed) => (
          <button key={speed} type="button" className="chip" aria-pressed={settings.speed === speed}
            onClick={() => save({ speed })}>{speedText(speed)}</button>
        ))}
      </div>
      <h3 id="reading-formatting">Agent formatting</h3>
      <div className="segmented" role="group" aria-labelledby="reading-formatting">
        {([["Clean", true], ["Raw", false]] as const).map(([label, cleanMarkdown]) => (
          <button key={label} type="button" aria-pressed={settings.cleanMarkdown === cleanMarkdown}
            onClick={() => save({ cleanMarkdown })}>{label}</button>
        ))}
      </div>
      <p className="fine">{settings.cleanMarkdown ? FORMATTING_HELP.clean : FORMATTING_HELP.raw}</p>
      <Notice>{action.problem}</Notice>
    </section>
  );
}

interface PickerProps {
  model: ModelView;
  settings: TtsSettings;
  change: ChangeSettings;
  preview: Preview;
  refresh: () => Promise<void>;
}

/** On a downloaded voice's card: its default speaker, and all of them to listen to and choose from. */
export function SpeakerPicker(props: PickerProps) {
  const { model, settings } = props;
  const speakers = useSpeakers(model.id);
  const [open, setOpen] = useState(false);
  const current = defaultSpeaker(speakers, settings, model.id);
  if (current === undefined) return null;
  return (
    <div className="speakers">
      <p>Default speaker: {speakerText(current)}</p>
      <button type="button" className="btn" aria-expanded={open} onClick={() => setOpen(!open)}>
        Preview voices ({speakers.length})
      </button>
      {open && <SpeakerList {...props} speakers={speakers} current={current} />}
    </div>
  );
}

function SpeakerList({ model, settings, change, preview, refresh, speakers, current }: PickerProps & {
  speakers: SpeakerInfo[]; current: SpeakerInfo;
}) {
  const action = useAction(refresh);
  const english = speakers.filter((speaker) => speaker.language === "en");
  const mixed = english.length > 0 && english.length < speakers.length;
  const [onlyEnglish, setOnlyEnglish] = useState(mixed && current.language === "en");
  const { playing, failed, play, stop } = preview;

  // Closing the list leaves no Stop button, so the sound ends with it.
  const playingHere = useRef(false);
  playingHere.current = playing?.modelId === model.id;
  useEffect(() => () => { if (playingHere.current) stop(); }, [stop]);

  // The row that goes has the only Stop button.
  function showEnglish() {
    setOnlyEnglish(true);
    if (playing?.modelId === model.id && !english.some((speaker) => speaker.id === playing.speakerId)) stop();
  }

  const setDefault = (speaker: SpeakerInfo) => void action.run(async () => {
    await change({ speaker: [model.id, speaker.id] });
    if (model.state !== "active") await activateModel(model.id);
  });

  return (
    <>
      {mixed && (
        <div className="chips" role="group" aria-label="Languages of the speakers">
          <button type="button" className="chip" aria-pressed={onlyEnglish}
            onClick={showEnglish}>English ({english.length})</button>
          <button type="button" className="chip" aria-pressed={!onlyEnglish}
            onClick={() => setOnlyEnglish(false)}>All ({speakers.length})</button>
        </div>
      )}
      <Notice>{failed === model.id && PREVIEW_PROBLEM}</Notice>
      <Notice>{action.problem}</Notice>
      <ul className="speaker-list" aria-label={`Speakers of ${modelInfo(model).name}`}>
        {(onlyEnglish ? english : speakers).map((speaker) => {
          const phase = playing?.modelId === model.id && playing.speakerId === speaker.id ? playing.phase : null;
          return (
            <li key={speaker.id}>
              <div className="speaker-name">
                <b>{speaker.name}</b>
                {speaker.detail !== null && <span className="badge">{speaker.detail}</span>}
                {phase !== null && <span role="status" className="fine">{phase === "loading" ? "Getting ready…" : "Playing"}</span>}
              </div>
              <button type="button" className="chip" aria-label={`${phase === null ? "Play" : "Stop"} ${speaker.name}`}
                onClick={() => phase === null ? void play(model.id, speaker.id, settings.speed) : stop()}>
                {phase === null ? "Play" : "Stop"}
              </button>
              {model.state === "active" && speaker.id === current.id
                ? <span className="badge on">Default</span>
                : <button type="button" className="chip" aria-label={`Set default: ${speaker.name}`} disabled={action.busy}
                    onClick={() => setDefault(speaker)}>Set default</button>}
            </li>
          );
        })}
      </ul>
    </>
  );
}
