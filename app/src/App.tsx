import { useEffect, useRef, useState } from "react";
import { useDownload } from "./actions";
import { AiWriting } from "./AiWriting";
import { Home } from "./Home";
import { Licenses } from "./Licenses";
import { Models } from "./Models";
import { Onboarding } from "./Onboarding";
import type { ModelKind } from "./api";
import { firstIncompleteStep, hasConsent, useSetup, type Setup } from "./setup";
import { Splash } from "./Splash";
import { Title } from "./ui";

function App() {
  const { setup, error, refresh } = useSetup();
  const contentRef = useRef<HTMLDivElement>(null);

  return (
    <>
      <Splash contentRef={contentRef} />
      <div ref={contentRef} className="app-shell">
        {setup ? (
          <>
            {error && (
              <div className="banner" role="alert">
                <p>We couldn’t check your phone just now.</p>
                <button type="button" className="btn" onClick={() => void refresh()}>Check again</button>
              </div>
            )}
            <Screens setup={setup} refresh={refresh} />
          </>
        ) : error ? (
          <main className="page">
            <Title>We couldn’t check your phone</Title>
            <p className="lead">Something went wrong while reading your setup. Nothing is lost.</p>
            <p className="fine">Details: {error.message}</p>
            <div className="actions"><button type="button" className="btn go" onClick={() => void refresh()}>Try again</button></div>
          </main>
        ) : (
          <main className="page"><p role="status">Checking your phone…</p></main>
        )}
      </div>
    </>
  );
}

function Screens({ setup, refresh }: { setup: Setup; refresh: () => Promise<void> }) {
  const download = useDownload(refresh);
  const [screen, setScreen] = useState<"onboarding" | "home" | "models" | "ai" | "licenses">(() =>
    firstIncompleteStep(setup.status, setup.models, hasConsent()) ? "onboarding" : "home",
  );
  const [modelKind, setModelKind] = useState<ModelKind>("stt");
  const { dismiss } = download;

  // Tauri turns Android's back gesture into "go back in the page's history", and closes the app
  // when there is none. So the screens behind Home get a history entry.
  function open(next: "models" | "ai" | "licenses") {
    history.pushState(null, "");
    setScreen(next);
  }
  function openModels(kind: ModelKind) {
    setModelKind(kind);
    open("models");
  }
  useEffect(() => {
    const goBack = () => {
      // Models has shown how the download ended. Other sub-screens haven't, so Home still has to.
      if (screen === "models") dismiss();
      setScreen((now) => (now === "onboarding" ? now : "home"));
    };
    window.addEventListener("popstate", goBack);
    return () => window.removeEventListener("popstate", goBack);
  }, [dismiss, screen]);

  switch (screen) {
    case "onboarding":
      return <Onboarding setup={setup} download={download} refresh={refresh} onDone={() => setScreen("home")} />;
    case "models":
      return <Models setup={setup} download={download} refresh={refresh} initialKind={modelKind} onBack={() => history.back()} />;
    case "ai":
      return <AiWriting onBack={() => history.back()} />;
    case "licenses":
      return <Licenses onBack={() => history.back()} />;
    case "home":
      return (
        <Home setup={setup} download={download} refresh={refresh}
          onOpenModels={openModels} onOpenAi={() => open("ai")} onOpenLicenses={() => open("licenses")} />
      );
  }
}

export default App;
