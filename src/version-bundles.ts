export interface VersionBundle {
  id: string;
  label: string;
  versions: readonly string[];
}

export const versionBundles: readonly VersionBundle[] = [
  {
    id: "bundle_1_21_4_to_1_21_11",
    label: "1.21.4–1.21.11 (Pale Garden generation)",
    versions: ["1.21.11", "1.21.10", "1.21.9", "1.21.8", "1.21.7", "1.21.6", "1.21.5", "1.21.4"],
  },
  {
    id: "bundle_1_21_to_1_21_3",
    label: "1.21–1.21.3 (Trial Chambers generation)",
    versions: ["1.21.3", "1.21.2", "1.21.1", "1.21"],
  },
  {
    id: "bundle_1_20_4_to_1_20_6",
    label: "1.20.4–1.20.6 (Cherry Grove generation)",
    versions: ["1.20.6", "1.20.5", "1.20.4"],
  },
];

export function versionBundleFor(version: string): VersionBundle | undefined {
  return versionBundles.find(bundle => bundle.versions.includes(version));
}

export function generationBundleLabel(version: string): string {
  return versionBundleFor(version)?.label ?? "Legacy generation";
}
