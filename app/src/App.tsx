import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type VersionState =
  | { status: "loading" }
  | { status: "loaded"; version: string }
  | { status: "error"; message: string };

function App() {
  const [versionState, setVersionState] = useState<VersionState>({ status: "loading" });

  useEffect(() => {
    let active = true;

    invoke<string>("core_version")
      .then((version) => {
        if (active) setVersionState({ status: "loaded", version });
      })
      .catch((error: unknown) => {
        if (!active) return;
        const message = error instanceof Error ? error.message : String(error);
        setVersionState({ status: "error", message });
      });

    return () => {
      active = false;
    };
  }, []);

  return (
    <main className="shell">
      <div className="brand-mark" aria-hidden="true">
        <span />
        <span />
        <span />
        <span />
      </div>
      <p className="eyebrow">OFFLINE VOICE INPUT</p>
      <h1>Wispr Free</h1>
      <p className="summary">Your voice. Your model. Your phone.</p>
      {versionState.status === "loading" && <p className="version">Loading core version…</p>}
      {versionState.status === "loaded" && (
        <p className="version">Core version: {versionState.version}</p>
      )}
      {versionState.status === "error" && (
        <p className="error" role="alert">
          Could not load core version: {versionState.message}
        </p>
      )}
    </main>
  );
}

export default App;
