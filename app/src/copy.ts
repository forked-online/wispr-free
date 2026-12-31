import type { AiKeyErrorKind, AiProfile, AiProvider, ApiError, HfProblem, ModelKind, ModelView, SettingsTarget, SpeakerInfo } from "./api";
import type { DownloadOutcome } from "./actions";
import { spaceNeeded, type MemoryNeed } from "./setup";

interface ModelInfo {
  name: string;
  /** The name the model's makers use. */
  exactName: string;
  description: string;
}

const MODELS = new Map<string, ModelInfo>([
  ["lite", {
    name: "Light", exactName: "Moonshine Tiny v2",
    description: "The smallest download. Quick, but it makes a few more mistakes.",
  }],
  ["standard", {
    name: "Balanced", exactName: "Parakeet TDT 110M",
    description: "Quick, and gets most words right. A good pick for newer phones.",
  }],
  ["high", {
    name: "Most accurate", exactName: "Parakeet TDT 0.6B v2",
    description: "Makes the fewest mistakes. Slower, and needs a phone with lots of memory.",
  }],
]);

/**
 * The app's own words for the models it ships with; they win over the list's name. By kind, because
 * a newer list may reuse an id for a model of the other kind.
 */
const MODELS_BY_ID: Record<ModelKind, Map<string, ModelInfo>> = { stt: new Map([
  ["moonshine-tiny-en-v2", MODELS.get("lite")!],
  ["parakeet-tdt-110m-int8", MODELS.get("standard")!],
  ["parakeet-tdt-0-6b-v2-int8", MODELS.get("high")!],
  ["indicconformer-hi-ctc-int8", {
    name: "Hindi", exactName: "IndicConformer Hindi",
    description: "Made for Hindi, written in Devanagari. Still being tested on phones.",
  }],
  ["indicconformer-ta-ctc-int8", {
    name: "Tamil", exactName: "IndicConformer Tamil",
    description: "Made for Tamil. Still being tested on phones.",
  }],
  ["omnilingual-asr-300m-ctc-int8", {
    name: "Many languages", exactName: "Omnilingual ASR 300M",
    description: "One model for many languages. A big download, still being tested on phones.",
  }],
  ["tinyasr-en-es-it-pt", {
    name: "TinyASR English", exactName: "TinyASR en-es-it-pt by Telegram",
    description: "English, Spanish, Italian and Portuguese. A small download that finds the language itself. Still being tested on phones.",
  }],
  ["tinyasr-hi-mr-ur", {
    name: "TinyASR Hindi", exactName: "TinyASR hi-mr-ur by Telegram",
    description: "Hindi, Marathi and Urdu. A small download that finds the language itself. Still being tested on phones.",
  }],
  ["tinyasr-ta-te-kn-ml", {
    name: "TinyASR South Indian", exactName: "TinyASR ta-te-kn-ml by Telegram",
    description: "Tamil, Telugu, Kannada and Malayalam. A small download that finds the language itself. Still being tested on phones.",
  }],
  ["tinyasr-gu-bn-pa-si-or-as", {
    name: "TinyASR Indic", exactName: "TinyASR gu-bn-pa-si-or-as by Telegram",
    description: "Gujarati, Bengali, Punjabi, Sinhala, Odia and Assamese. A small download that finds the language itself. Still being tested on phones.",
  }],
]), tts: new Map([
  ["supertonic-tts-int8", {
    name: "Supertonic", exactName: "Supertonic by Supertone",
    description: "Ten English voices. The smallest and quickest to start speaking.",
  }],
  ["supertonic-3-tts-int8", {
    name: "Supertonic 3", exactName: "Supertonic 3 by Supertone",
    description: "A newer, larger Supertonic. Still being tested on phones.",
  }],
  ["kokoro-int8-en-v1-0", {
    name: "Kokoro", exactName: "Kokoro 82M by hexgrad",
    description: "Many voices, but slower to start speaking. Still being tested on phones.",
  }],
]) };

/** Then the list's own name for a model the app has no words for, then its tier's, then its id. */
export const modelInfo = (model: ModelView): ModelInfo =>
  MODELS_BY_ID[model.kind].get(model.id)
  ?? (model.name ? { name: model.name, exactName: model.name, description: "" } : undefined)
  ?? (model.kind === "stt" ? MODELS.get(model.tier) : undefined)
  ?? { name: model.id, exactName: model.id, description: "" };

const languages = new Intl.DisplayNames("en", { type: "language" });
/** "und" is BCP-47 for a language nobody stated, as for most models added from Hugging Face. */
export const languageName = (code: string): string => code === "und" ? "Unknown language" : languages.of(code) ?? code;
export const languageNames = (model: ModelView): string => model.languages.map(languageName).join(", ");

/** Counts in thousands, like Android's own storage screen. */
export const formatBytes = (bytes: number): string =>
  bytes >= 1e9 ? `${(bytes / 1e9).toFixed(1)} GB` : `${Math.round(bytes / 1e6)} MB`;

export const UNKNOWN = "unknown";

export const ramText = (available: number | null, total: number | null): string =>
  available !== null && total !== null ? `${formatBytes(available)} free of ${formatBytes(total)}`
    : total !== null ? `${formatBytes(total)} in total` : UNKNOWN;

export const memoryText = (need: MemoryNeed): string =>
  need.measured ? `about ${formatBytes(need.bytes)}, measured on your phone` : `at least ${formatBytes(need.bytes)}`;

export const MEASURE_HINT: Record<ModelKind, string> = {
  stt: "Compare models to measure it",
  tts: "Compare voices to measure it",
};

/** How fast a voice speaks; null when it was never measured or made no audio. */
export function voiceSpeed(synthMs: number | undefined, audioMs: number | undefined): { rtf: string; text: string; slow: boolean } | null {
  if (synthMs === undefined || !audioMs) return null;
  const times = audioMs / Math.max(synthMs, 1);
  const slow = synthMs > audioMs;
  const text = slow ? "slower than speech"
    : times < 1.1 ? "about as fast as speech"
      : `${times >= 10 ? Math.floor(times) : times.toFixed(1).replace(".0", "")}× faster than speech`;
  return { rtf: `${(synthMs / audioMs).toFixed(2)}×`, text, slow };
}

export const memoryWarning = (available: number, need: MemoryNeed): string =>
  `Your phone has ${formatBytes(available)} free; this model needs about ${formatBytes(need.bytes)}. It may be slow or close other apps.`;

const ERRORS: Record<ApiError["kind"], string> = {
  network: "We couldn’t get the file. Check your internet connection, then try again.",
  checksum: "The file arrived damaged, so we threw it away. Try again.",
  storage: "Your phone couldn’t save the change. Free up some space, then try again.",
  cancelled: "Download stopped.",
  busy: "An earlier download is still running. Wait a few minutes, or stop it and try again.",
  notInstalled: "This model is no longer on your phone. Download it again.",
  unknownModel: "This version of the app doesn’t know that model.",
  unsupported: "This only works in the Android app.",
  internal: "Something went wrong in the app. Try again.",
};

export const errorText = (error: ApiError): string => ERRORS[error.kind];

export const settingsErrorText = (error: ApiError): string =>
  error.kind === "unsupported" ? ERRORS.unsupported : "That screen didn’t open. Open your phone’s Settings and look for it there.";

export function downloadText(outcome: DownloadOutcome, model: ModelView, active: ModelView | undefined, freeBytes: number | null): string {
  switch (outcome) {
    case "done":
      return model.state === "active"
        ? `${modelInfo(model).name} is ready and in use.`
        : `${modelInfo(model).name} is on your phone. Switch to it whenever you like.`;
    case "cancelled":
      return ERRORS.cancelled;
    case "stopRequested":
      return "The earlier download is stopping. Try again in a moment.";
    case "lowSpace": {
      const free = freeBytes === null ? "" : ` Your phone has ${formatBytes(freeBytes)} free.`;
      return `This model needs about ${formatBytes(spaceNeeded(model))} free.${free} Make some room, then try again.`;
    }
    default:
      return active ? `${ERRORS[outcome]} ${modelInfo(active).name} still works.` : ERRORS[outcome];
  }
}

/** A model the user added from Hugging Face; its id is made by huggingface.rs. */
export const isUserModel = (model: ModelView): boolean => model.id.startsWith("hf-") && !model.inCatalog;

const ENGINES: Record<string, string> = {
  "nemo-transducer": "NeMo transducer",
  "moonshine-v2": "Moonshine v2",
  "nemo-ctc": "NeMo CTC",
  "omnilingual-ctc": "Omnilingual CTC",
  whisper: "Whisper",
  "tiny-asr": "TinyASR",
  supertonic: "Supertonic",
  kokoro: "Kokoro",
};
export const engineName = (engine: string): string => ENGINES[engine] ?? engine;

export const HF_PRIVACY = "Checking contacts Hugging Face; it sees your IP address, as with any website.";
export const MODEL_TAB_ADD = "Add a model";
export const MODEL_CATALOG_TITLE = "From our catalog";
export const MODEL_HF_TITLE = "From Hugging Face";

/** What the Models screen says about each kind of model. */
export const KINDS: Record<ModelKind, {
  label: string;
  lead: string;
  none: string;
  hfHelp: string;
  search: { label: string; target: SettingsTarget; error: string };
  /** Shown on a checked Hugging Face model while the other kind is on screen. */
  elsewhere: string;
}> = {
  stt: {
    label: "Speech to text",
    lead: "A speech model turns your voice into text, right on your phone. Keep one or several.",
    none: "No models on your phone yet. Open Add a model to get one.",
    hfHelp: "Only sherpa-onnx speech models work here: NeMo transducer or CTC, Moonshine v2 and Whisper.",
    search: {
      label: "Find models that work", target: "modelSearch",
      error: "The browser didn’t open. Search Hugging Face for “sherpa-onnx” instead.",
    },
    elsewhere: "This model turns speech into text. Once downloaded, it’s under Speech to text.",
  },
  tts: {
    label: "Text to speech",
    lead: "A voice reads text aloud, right on your phone. Keep one or several.",
    none: "No voices on your phone yet. Open Add a model to get one.",
    hfHelp: "Only sherpa-onnx voices work here: Supertonic, and Kokoro with its English lexicon.",
    search: {
      label: "Find voices that work", target: "voiceSearch",
      error: "The browser didn’t open. Search Hugging Face for “sherpa-onnx-supertonic” instead.",
    },
    elsewhere: "This is a voice. Once downloaded, it’s under Text to speech.",
  },
};

export function deleteText(model: ModelView): string {
  const frees = `frees ${formatBytes(model.sizeBytes)}. You can download it again later.`;
  const { name } = modelInfo(model);
  if (model.state !== "active") return `Deleting ${name} ${frees}`;
  return model.kind === "tts"
    ? `Deleting ${name} stops reading aloud until you choose another voice. It ${frees}`
    : `Deleting ${name} stops dictation until you choose another model. It ${frees}`;
}

/** "1.0×", "1.25×", as the hold menu and the player show it (speedText in TtsController.kt). */
export const speedText = (speed: number): string => `${speed.toFixed(2).replace(/0$/, "")}×`;

/** "Heart · US F"; only the name when the voice's files say no more. */
export const speakerText = (speaker: SpeakerInfo): string =>
  speaker.detail === null ? speaker.name : `${speaker.name} · ${speaker.detail}`;

export const PREVIEW_PROBLEM = "That voice didn’t play. Try again.";
export const FORMATTING_HELP = {
  clean: "Skips code and leaves out Markdown signs.",
  raw: "Reads everything as it is written, code and signs too.",
};

export const COMPARE_VOICES =
  "Each voice on your phone speaks the same short text, one after another; no microphone needed. Then listen to each one. The samples are deleted when you leave.";
export const VOICE_SLOW = "It will pause between sentences on this phone.";
export const NO_SAMPLE = "Its sample wasn’t kept.";
export const SAMPLE_PROBLEM = "The sample didn’t play. Try again.";
export const SAMPLE_GONE = "That sample is gone. Run the benchmark again to hear it.";
export const READ_ALOUD_HOW =
  "Select text in any app and tap Speak. Or share it to Speak with Wispr or Add to Wispr queue.";

const HF_PROBLEMS: Record<Exclude<HfProblem, "trainingWeights">, string> = {
  badLink: "That isn’t a Hugging Face model link. Paste one like https://huggingface.co/owner/model.",
  notFound: "We couldn’t find that model on Hugging Face. Check the link.",
  private: "That model is private. Only public models can be added.",
  gated: "That model asks you to accept terms on Hugging Face first. Only open models can be added.",
  noCommit: "Hugging Face didn’t say which version to download. Try again later.",
  moonshineV1: "This looks like Moonshine v1. Moonshine v1 is not supported; try a Moonshine v2 model.",
  noEngine: "This repo holds no speech model we can run.",
  missingLexicon: "This voice needs an English lexicon file, and the repo has none. Look for a Kokoro repo with lexicon-us-en.txt.",
  severalModels: "This repo holds several models; link to one folder, or to one .tzf.gz file.",
  tooLarge: "Its files are too large for the app (more than 2 GB).",
  offline: "We couldn’t reach Hugging Face. Check your internet connection, then try again.",
  alreadyAdded: "You already added this model. It’s in My models.",
  badResponse: "Hugging Face sent an answer we couldn’t use. Try again later.",
};
/** `kind` is the one on screen: the text may name its search button. */
export const hfProblemText = (problem: HfProblem, kind: ModelKind): string => problem === "trainingWeights"
  ? `These are training weights, not a ready-to-run model. Tap ${KINDS[kind].search.label} and look for a sherpa-onnx version.`
  : HF_PROBLEMS[problem];

export const AI_MAX_NAME_CHARS = 40;
export const AI_MAX_PROMPT_CHARS = 4000;
export const AI_MAX_PROFILES = 20;

/** Profile colours, same order as `PALETTE` in crates/wispr-core/src/profiles.rs. */
export const PROFILE_COLORS: ReadonlyArray<{ value: string; name: string }> = [
  { value: "#6a48ff", name: "Violet" },
  { value: "#53e0a4", name: "Mint" },
  { value: "#ffd23f", name: "Sun" },
  { value: "#ff5f6d", name: "Coral" },
  { value: "#4cc3ff", name: "Sky" },
  { value: "#ff8a3d", name: "Orange" },
  { value: "#e05bd6", name: "Pink" },
  { value: "#b8c0cc", name: "Grey" },
];

/** The saved colour, or the palette entry for the profile's position (as the Rust side does). */
export const profileColor = (profile: AiProfile, index: number): string =>
  profile.color ?? PROFILE_COLORS[index % PROFILE_COLORS.length]!.value;

/** The colour a new profile gets: the first one no profile shows yet. */
export function firstUnusedColor(profiles: readonly AiProfile[]): string {
  const used = profiles.map(profileColor);
  return (PROFILE_COLORS.find((color) => !used.includes(color.value))
    ?? PROFILE_COLORS[profiles.length % PROFILE_COLORS.length]!).value;
}

export const AI_PROVIDERS: ReadonlyArray<{ id: AiProvider; name: string }> = [
  { id: "openrouter", name: "OpenRouter" },
  { id: "opencode-go", name: "OpenCode Go" },
];

export const providerName = (provider: AiProvider): string =>
  AI_PROVIDERS.find((item) => item.id === provider)?.name ?? provider;

export function aiKeyErrorText(error: AiKeyErrorKind, provider: AiProvider, status?: number): string {
  const name = providerName(provider);
  switch (error) {
    case "noKey":
      return "Save an API key first.";
    case "badKey":
      return `${name} rejected this key. Check it and save it again.`;
    case "offline":
      return `Couldn’t reach ${name}. Check your internet connection, then try again.`;
    case "timeout":
      return `${name} took too long to answer. Try again.`;
    case "provider":
      return status !== undefined
        ? `${name} returned an error (${status}). Try again later.`
        : `${name} returned an error. Try again later.`;
    case "empty":
      return `${name} didn’t return any models.`;
    case "tooLarge":
      return `${name}’s model list was too large to read.`;
    case "disabled":
      return "AI writing is off.";
    case "failed":
      return `Couldn’t check the key with ${name}. Try again.`;
  }
}
