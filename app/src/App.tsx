import { useEffect, useState } from "react";
import { useDownload } from "./actions";
import { Home } from "./Home";
import { Models } from "./Models";
import { Onboarding } from "./Onboarding";
import { firstIncompleteStep, hasConsent, useSetup, type Setup } from "./setup";
import { Title } from "./ui";

function App() {
  const { setup, error, refresh } = useSetup();

  if (setup) {
    return (
      <>
        {error && (
          <div className="banner" role="alert">
            <p>We couldn’t check your phone just now.</p>
            <button type="button" className="btn" onClick={() => void refresh()}>Check again</button>
          </div>
        )}
        <Screens setup={setup} refresh={refresh} />
      </>
    );
  }
  if (error) {
    return (
      <main className="page">
        <Title>We couldn’t check your phone</Title>
        <p className="lead">Something went wrong while reading your setup. Nothing is lost.</p>
        <p className="fine">Details: {error.message}</p>
        <div className="actions"><button type="button" className="btn go" onClick={() => void refresh()}>Try again</button></div>
      </main>
    );
  }
  return <main className="page"><p role="status">Checking your phone…</p></main>;
}

function Screens({ setup, refresh }: { setup: Setup; refresh: () => Promise<void> }) {
  const download = useDownload(refresh);
  const [screen, setScreen] = useState<"onboarding" | "home" | "models">(() =>
    firstIncompleteStep(setup.status, setup.models, hasConsent()) ? "onboarding" : "home",
  );
  const { dismiss } = download;

  // Tauri turns Android's back gesture into "go back in the page's history", and closes the app
  // when there is none. So Models gets a history entry.
  function openModels() {
    history.pushState(null, "");
    setScreen("models");
  }
  useEffect(() => {
    const leaveModels = () => {
      dismiss();
      setScreen((now) => (now === "models" ? "home" : now));
    };
    window.addEventListener("popstate", leaveModels);
    return () => window.removeEventListener("popstate", leaveModels);
  }, [dismiss]);

  switch (screen) {
    case "onboarding":
      return <Onboarding setup={setup} download={download} refresh={refresh} onDone={() => setScreen("home")} />;
    case "models":
      return <Models setup={setup} download={download} refresh={refresh} onBack={() => history.back()} />;
    case "home":
      return <Home setup={setup} download={download} refresh={refresh} onOpenModels={openModels} />;
  }
}

export default App;
