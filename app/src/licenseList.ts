/** The shape of licenses.json, which scripts/licenses.mjs writes. Numbers in `texts` point into the list's own `texts`. */
export interface LicenseList {
  gpl: number;
  models: LicensedModel[];
  groups: { title: string; packages: LicensedPackage[] }[];
  texts: string[];
}

export interface LicensedModel {
  id: string;
  license: string;
  attribution: string;
  source: string;
  licenseUrl?: string;
  texts?: number[];
}

export interface LicensedPackage {
  name: string;
  version?: string;
  /** The license we use it under. `offered` is set when its authors let us choose. */
  license: string;
  offered?: string;
  source: string;
  note?: string;
  /** The package has no full license text, so `texts` has the standard one. */
  standard?: boolean;
  authors?: string[];
  texts: number[];
}

/** The list is large, so it is its own file that loads when the screen opens. */
export const loadLicenses = async (): Promise<LicenseList> => (await import("./licenses.json")).default;
