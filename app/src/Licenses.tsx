import { useCallback, useEffect, useState, type ReactNode } from "react";
import { loadLicenses, type LicensedPackage, type LicenseList } from "./licenseList";
import { BackButton, Title } from "./ui";

export function Licenses({ onBack }: { onBack: () => void }) {
  const [list, setList] = useState<LicenseList | "loading" | "failed">("loading");
  const load = useCallback(() => {
    setList("loading");
    loadLicenses().then(setList, () => setList("failed"));
  }, []);
  useEffect(load, [load]);

  return (
    <main className="page licenses">
      <header className="top"><BackButton onClick={onBack} /></header>
      <Title>Licenses</Title>
      <p className="lead">Wispr Free is free software under <span className="nowrap">GPL-3.0</span>. You may use it, study it, change it and share it. If you share it, pass on the same rights.</p>
      <p>The source code is at <span className="url">https://github.com/forked-online/wispr-free</span></p>
      <p>Wispr Free comes without any warranty, as far as the law allows.</p>
      {list === "loading" && <p role="status">Loading the list…</p>}
      {list === "failed" && (
        <>
          <p role="alert" className="notice">We couldn’t open the list of licenses.</p>
          <button type="button" className="btn" onClick={load}>Try again</button>
        </>
      )}
      {typeof list === "object" && <Everything list={list} />}
    </main>
  );
}

function Everything({ list }: { list: LicenseList }) {
  const texts = (numbers: number[]) => numbers.map((number) => <pre key={number}>{list.texts[number]}</pre>);
  return (
    <>
      <Expandable summary="The full GPL-3.0 text">{() => texts([list.gpl])}</Expandable>

      <section className="section">
        <h2>Speech models</h2>
        {list.models.map((model) => (
          <div key={model.id} className="credit">
            <p>{model.attribution}</p>
            {model.licenseUrl && <p className="url">{model.licenseUrl}</p>}
            {model.texts && <Expandable summary="License text">{() => texts(model.texts ?? [])}</Expandable>}
          </div>
        ))}
      </section>

      {list.groups.map((group) => (
        <section key={group.title} className="section">
          <h2>{group.title}</h2>
          <div className="packages">
            {group.packages.map((item) => (
              <Expandable key={`${item.name} ${item.version}`} summary={<PackageName item={item} />}>
                {() => (
                  <>
                    <p className="url">{item.source}</p>
                    {item.note && <p>{item.note}</p>}
                    {item.offered && <p>Its authors offer {item.offered}. We use it under {item.license}.</p>}
                    {item.authors && <p>Authors: {item.authors.join(", ")}</p>}
                    {item.standard && <p>This package doesn’t include the full license text, so this is the standard text.</p>}
                    {texts(item.texts)}
                  </>
                )}
              </Expandable>
            ))}
          </div>
        </section>
      ))}
    </>
  );
}

function PackageName({ item }: { item: LicensedPackage }) {
  return (
    <span>
      <b>{item.name}</b>
      <span className="fine">{item.version ? `${item.version}, ${item.license}` : item.license}</span>
    </span>
  );
}

/** Some texts are hundreds of kilobytes, so the content exists only while it is open. */
function Expandable({ summary, children }: { summary: ReactNode; children: () => ReactNode }) {
  const [open, setOpen] = useState(false);

  function onToggle(details: HTMLDetailsElement) {
    setOpen(details.open);
    // Closed from deep inside a long text: go back to the entry, not to whatever moved up here.
    const { top } = details.getBoundingClientRect();
    if (!details.open && top < 0) document.documentElement.scrollTop += top;
  }

  return (
    <details onToggle={(event) => onToggle(event.currentTarget)}>
      <summary>{summary}</summary>
      {open && children()}
    </details>
  );
}
