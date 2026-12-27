import { useState } from "react";
import { useAction, type Download } from "./actions";
import { activateModel, type ModelView } from "./api";
import { formatBytes, modelInfo } from "./copy";
import { activeModel, CONSENT_KEY, firstIncompleteStep, hasConsent, needsBatteryHelp, type Setup, type Step } from "./setup";
import { BackButton, DownloadProgress, DownloadResult, HowTo, Icon, Notice, Title } from "./ui";

interface Props {
  setup: Setup;
  download: Download;
  refresh: () => Promise<void>;
  onDone: () => void;
}

type StepProps = Props & { onNext: () => void };

export function Onboarding(props: Props) {
  const { setup, download, onDone } = props;
  const firstMissing = () => firstIncompleteStep(setup.status, setup.models, hasConsent());
  const [step, setStep] = useState<Step>(() => firstMissing() ?? "welcome");
  // The model comes last, so having one at launch means the setup was finished once. Then only
  // the broken part needs fixing.
  const [setUpBefore] = useState(() => hasConsent() && activeModel(setup.models) !== undefined);

  const steps: Step[] = ["welcome", "consent", "service", "microphone", "model"];
  if (needsBatteryHelp(setup.status)) steps.push("battery");
  steps.push("try");
  const index = steps.indexOf(step);

  function go(next: Step | null | undefined) {
    download.dismiss();
    if (next) setStep(next);
    else onDone();
  }
  const onNext = () => go(setUpBefore ? firstMissing() : steps[index + 1]);

  const stepProps = { ...props, onNext };
  return (
    <main className="page">
      <header className="top">
        {index > 0 && <BackButton onClick={() => go(steps[index - 1])} />}
        <p>Step {index + 1} of {steps.length}</p>
        <progress aria-hidden="true" value={index + 1} max={steps.length} />
      </header>
      {/* The key gives every step a fresh heading, which then takes the focus. */}
      <div className="step" key={step}>
        {step === "welcome" && <Welcome onNext={onNext} />}
        {step === "consent" && <Consent onNext={onNext} />}
        {step === "service" && <Service {...stepProps} wasOn={setUpBefore} />}
        {step === "microphone" && <MicrophoneStep {...stepProps} />}
        {step === "model" && <ModelStep {...stepProps} />}
        {step === "battery" && <Battery {...stepProps} />}
        {step === "try" && <TryIt onNext={onNext} />}
      </div>
    </main>
  );
}

function Welcome({ onNext }: { onNext: () => void }) {
  return (
    <>
      <div className="shout">
        <Title><span>Your voice.</span> <span className="v">Your model.</span> <span className="s">Your phone.</span></Title>
      </div>
      <div className="scene" aria-hidden="true">
        <p>Running five minutes late, save me a seat.</p>
        <span className="bubble"><Icon name="mic" /></span>
      </div>
      <p className="lead">Talk instead of typing. Keep your keyboard.</p>
      <ul className="promises">
        <li><Icon name="check" />Your voice stays on your phone.</li>
        <li><Icon name="check" />Works offline after one download.</li>
        <li><Icon name="check" />No account. No subscription.</li>
      </ul>
      <div className="actions"><button type="button" className="btn go" onClick={onNext}>Get started</button></div>
    </>
  );
}

// This has to say the same as dictation_accessibility_description in the Android strings.
function Consent({ onNext }: { onNext: () => void }) {
  function agree() {
    localStorage.setItem(CONSENT_KEY, "yes");
    onNext();
  }
  return (
    <>
      <Title>What it reads, and why</Title>
      <p className="lead">Wispr Free uses Android’s Accessibility service. Here is exactly how.</p>
      <dl className="terms">
        <div><dt>What it reads</dt><dd>It notices which text box you are in, so it can show its button. When you tap the button, it reads the text in that box.</dd></div>
        <div><dt>Why</dt><dd>To put your new words in the right place.</dd></div>
        <div><dt>What never happens</dt><dd>
          <ul className="nevers">
            <li><Icon name="cross" />Nothing you say or write is sent.</li>
            <li><Icon name="cross" />Nothing you say or write is stored.</li>
            <li><Icon name="cross" />Password boxes are never read.</li>
          </ul>
        </dd></div>
        <div><dt>If the text box won’t take your words</dt><dd>They are copied, so you can paste them yourself.</dd></div>
      </dl>
      <div className="actions"><button type="button" className="btn go" onClick={agree}>I agree</button></div>
    </>
  );
}

function Service({ setup, refresh, onNext, wasOn }: StepProps & { wasOn: boolean }) {
  const action = useAction(refresh);
  const on = setup.status.accessibilityEnabled;
  return (
    <>
      <Title>Turn on the service</Title>
      <p className="lead">This lets the round button appear next to text boxes.</p>
      {wasOn && !on && needsBatteryHelp(setup.status) && (
        <p className="notice">It was on before. Your phone may have switched it off by itself.</p>
      )}
      <ol className="list">
        <li>Open the Accessibility settings.</li>
        <li>Find <b>Wispr Free dictation</b>. It may be under “Downloaded apps” or “Installed services”.</li>
        <li>Turn it on, then come back here.</li>
      </ol>
      <details>
        <summary>The switch is greyed out?</summary>
        <p>Android locks this switch for apps that didn’t come from an app store. You can unlock it:</p>
        <ol className="list">
          <li>Open the app info with the button below.</li>
          <li>Tap <b>⋮</b> at the top right. If it isn’t there, tap the greyed-out switch once and come back.</li>
          <li>Tap <b>Allow restricted settings</b>.</li>
          <li>Go back and turn on the service.</li>
        </ol>
        <button type="button" className="btn" onClick={action.openAppInfo}>Open app info</button>
      </details>
      <Notice>{action.problem}</Notice>
      <State on={on} yes="The service is on." no="The service is off." />
      <div className="actions">
        {on
          ? <button type="button" className="btn go" onClick={onNext}>Continue</button>
          : <button type="button" className="btn go" onClick={action.openAccessibility}>Open Accessibility settings</button>}
      </div>
    </>
  );
}

function MicrophoneStep({ setup, refresh, onNext }: StepProps) {
  const action = useAction(refresh);
  const { microphone } = setup.status;
  const on = microphone === "granted";
  return (
    <>
      <Title>Let it hear you</Title>
      <p className="lead">The microphone is on only after you tap the round button, until you tap the check mark or cancel.</p>
      <div className="pill" aria-hidden="true">
        <span>0:04</span>
        <span className="wave"><i /><i /><i /><i /><i /><i /><i /></span>
        <span className="glyph cancel"><Icon name="cross" /></span>
        <span className="glyph confirm"><Icon name="check" /></span>
      </div>
      <p>When your phone asks, choose <b>While using the app</b>.</p>
      {microphone === "denied" && (
        <p className="notice">If your phone doesn’t ask again, open the app settings, tap Permissions and allow the microphone.</p>
      )}
      <Notice>{action.problem}</Notice>
      <State on={on} yes="The microphone is allowed." no="The microphone isn’t allowed yet." />
      <div className="actions">
        {on
          ? <button type="button" className="btn go" onClick={onNext}>Continue</button>
          : <button type="button" className="btn go" disabled={action.busy} onClick={action.askForMicrophone}>Allow microphone</button>}
        {microphone === "denied" && <button type="button" className="btn" onClick={action.openAppInfo}>Open app settings</button>}
      </div>
    </>
  );
}

function ModelStep({ setup, download, refresh, onNext }: StepProps) {
  const { status } = setup;
  // Dictation needs a speech-to-text model; voices are optional and have their own place on Home.
  const models = setup.models.filter((model) => model.kind === "stt");
  const action = useAction(refresh);
  const [picked, setPicked] = useState<string | null>(null);
  const { running } = download;
  const chosen = models.find((model) => model.id === (running?.id ?? picked))
    ?? activeModel(models)
    ?? models.find((model) => model.recommended)
    ?? models[0];
  if (!chosen) return <><Title>No speech models</Title><p className="lead">This version of the app has no speech models. Install the latest version.</p></>;

  return (
    <>
      <Title>Pick a speech model</Title>
      <p className="lead">It turns your voice into text on your phone. This is the only download, and you can switch later.</p>
      <fieldset className="choices" disabled={running !== null}>
        <legend className="hidden">Speech model</legend>
        {models.map((model) => (
          <ModelChoice key={model.id} model={model} checked={model.id === chosen.id} onPick={() => setPicked(model.id)} />
        ))}
      </fieldset>
      <div className="actions">
        <DownloadResult download={download} setup={setup} model={chosen} />
        <Notice>{action.problem}</Notice>
        {running
          ? <DownloadProgress running={running} name={modelInfo(chosen).name} onCancel={() => void download.cancel()} />
          : chosen.state === "active"
            ? <button type="button" className="btn go" onClick={onNext}>Continue</button>
            : chosen.state === "ready"
              ? <button type="button" className="btn go" disabled={action.busy} onClick={() => void action.run(() => activateModel(chosen.id))}>Use {modelInfo(chosen).name}</button>
              : <button type="button" className="btn go" onClick={() => void download.start(chosen, status.freeBytes)}>Download {modelInfo(chosen).name} ({formatBytes(chosen.sizeBytes)})</button>}
      </div>
    </>
  );
}

function ModelChoice({ model, checked, onPick }: { model: ModelView; checked: boolean; onPick: () => void }) {
  const { name, exactName, description } = modelInfo(model);
  return (
    <label className="choice">
      <input type="radio" name="model" checked={checked} onChange={onPick} />
      <span>
        <span className="choice-head"><b>{name}</b> <span>{formatBytes(model.sizeBytes)}</span></span>
        <span className="exact">{exactName}</span>
        <span>{description}</span>
        {model.recommended && <span className="badge best">Best for your phone</span>}
      </span>
    </label>
  );
}

function Battery({ setup, refresh, onNext }: StepProps) {
  const action = useAction(refresh);
  const free = setup.status.batteryUnrestricted;
  return (
    <>
      <Title>Keep it running</Title>
      <p className="lead">Your phone likes to stop apps to save power. Then the round button disappears. Two settings help.</p>
      <ol className="list">
        <li><b>Battery.</b> Open the battery settings, find Wispr Free and choose “Don’t optimize” or “Unrestricted”.</li>
        <li><b>Autostart.</b> In your phone’s Settings, search for “Autostart” and turn it on for Wispr Free.</li>
      </ol>
      <p className="fine">The names can be a little different on your phone.</p>
      <Notice>{action.problem}</Notice>
      <State on={free} yes="Battery: no limits. Nice." no="Battery: your phone may still stop the app." />
      <div className="actions">
        {free
          ? <button type="button" className="btn go" onClick={onNext}>Continue</button>
          : <button type="button" className="btn go" onClick={action.openBattery}>Open battery settings</button>}
        {!free && <button type="button" className="btn" onClick={onNext}>Skip for now</button>}
      </div>
    </>
  );
}

// No text box here: the service ignores this app on purpose (isOwnApp in FieldEligibility.kt).
function TryIt({ onNext }: { onNext: () => void }) {
  return (
    <>
      <Title>Try it</Title>
      <p className="lead">Open another app, like your notes or a chat. The round button doesn’t show up in this one.</p>
      <HowTo />
      <p>Wispr Free never presses Send. You always do that yourself.</p>
      <div className="actions"><button type="button" className="btn go" onClick={onNext}>Done</button></div>
    </>
  );
}

function State({ on, yes, no }: { on: boolean; yes: string; no: string }) {
  return (
    <p role="status" className="state" data-ok={on}>
      <span className="mark"><Icon name={on ? "check" : "alert"} /></span>{on ? yes : no}
    </p>
  );
}
