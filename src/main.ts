import { rankVariantCandidates, scanBorder, forgetBorder } from "./border-search";
import { invoke } from "@tauri-apps/api/core";
import { searchBiomes, searchTitle, setupAreaSearch } from "./area-search";
import type { SearchGroup, SearchRequest, SearchResult } from "./area-search";
import { biomeAvailableInVersion, biomeUnavailableReason, biomesForDimensions, biomeRegistry } from "./biome-registry";
import { inspectViews, showDiagnostics, reviewFrame, usableProfile } from "./photo-relief";
import { setupCameraTool } from "./camera-tool";

interface SearchSnapshot {
  mode: string;
  request: SearchRequest;
  result: SearchResult;
  screenshotNames: string[];
  screenshotBiomes?: (number | null)[];
  viewLabels?: string[];
}

interface SavedSearchSummary {
  id: string;
  name: string;
  savedAt: number;
}

interface SavedSearch extends SavedSearchSummary {
  snapshot: SearchSnapshot;
}

function element<T extends HTMLElement>(id: string): T {
  const found = document.getElementById(id);
  if (!found) throw new Error(`Missing element: ${id}`);
  return found as T;
}

window.addEventListener("DOMContentLoaded", () => {
  const home = element("home-view");
  const wizard = element("wizard-view");
  const savedNav = element<HTMLButtonElement>("saved-nav");
  const wizardNav = element<HTMLButtonElement>("wizard-nav");
  const libraryStatus = element("library-status");
  const library = element("saved-searches");
  const libraryEmpty = element("library-empty");
  const progress = Array.from(document.querySelectorAll<HTMLButtonElement>("#wizard-progress button"));
  const panels = ["search-mode", "world-details", "screenshot-step", "area-step", "area-results"].map(element);
  const resultsStep = panels.length - 1;
  const cameraPanel = element("camera-step");
  const cameraLabel = element("wizard-second-label");
  const camera = setupCameraTool();
  const returnToArea = element<HTMLButtonElement>("camera-return");
  returnToArea.onclick = () => {
    modeForm.querySelector<HTMLInputElement>("[value='photos']")!.checked = true;
    showStep(snapshot ? resultsStep : 2);
    returnToArea.hidden = true;
  };
  const modeForm = element<HTMLFormElement>("mode-form");
  const worldForm = element<HTMLFormElement>("world-form");
  const areaForm = element<HTMLFormElement>("area-form");
  const saveForm = element<HTMLFormElement>("save-form");
  const screenshotInput = element<HTMLInputElement>("screenshots");
  const screenshots = element("screenshot-list");
  const findButton = areaForm.querySelector<HTMLButtonElement>('button[type="submit"]')!;
  const saveButton = saveForm.querySelector<HTMLButtonElement>('[type="submit"]')!;
  const finishButton = element<HTMLButtonElement>("finish-unsaved");
  const searchName = element<HTMLInputElement>("search-name");
  const cancelArea = element<HTMLButtonElement>("cancel-area");
  const pauseBorder = element<HTMLButtonElement>("pause-border");
  const clearBorder = element<HTMLButtonElement>("forget-border");
  let pauseRequested = false;
  pauseBorder.onclick = () => {
    pauseRequested = true;
    pauseBorder.disabled = true;
    areaStatus.textContent = "Pausing…";
    void invoke("cancel_area_search").catch(error => { areaStatus.textContent = String(error); });
  };
  clearBorder.onclick = () => {
    if (searching) return;
    if (clearBorder.textContent !== "Confirm clearing progress") {
      clearBorder.textContent = "Confirm clearing progress";
      setTimeout(() => { clearBorder.textContent = "Clear saved scan progress"; }, 4000);
      return;
    }
    forgetBorder();
    clearBorder.textContent = "Clear saved scan progress";
    areaStatus.textContent = "Checkpoint cleared. Saved searches are unchanged.";
  };
  let searching = false;
  cancelArea.addEventListener("click", () => {
    if (!searching) return;
    revision++;
    areaStatus.textContent = "Cancelling…";
    void invoke("cancel_area_search").catch(error => { areaStatus.textContent = String(error); });
  });
  const areaStatus = element("area-status");
  const saveStatus = element("save-status");
  const area = setupAreaSearch(areaForm, worldForm);
  const attachments: { name: string; file?: File; excluded?: Set<number>; biome?: number }[] = [];
  const previewUrls: string[] = [];
  const photoMode = () => new FormData(modeForm).get("search-modes") === "photos";
  const photoClues = () => [...new Set(attachments.flatMap(({ biome }) => biome === undefined ? [] : [biome]))];
  const mix = document.createElement("section");
  mix.className = "biome-mix";
  mix.innerHTML = `
    <label>Biome filter distance in blocks
      <input name="biome-radius" type="number" min="128" max="512" step="1" value="192">
    </label>
    <label><input name="biome-ranking-only" type="checkbox"> Ranking only · do not exclude candidates</label>
    <label><input name="debug-ranking" type="checkbox"> Debug ranking · return Top 60 with score breakdowns</label>
    <small>Each pin must have all required biomes and no excluded biomes within this distance. Visible biome labels count as required. AI guesses only affect ranking. Biome names are exact. Sampling can miss small patches, so use Probably for uncertain labels.</small>
    <details><summary>Choose required and excluded biomes</summary>
      <input class="biome-rule-search" type="search" placeholder="Search biome clues">
      <div class="biome-rules"></div>
    </details>
    <small role="status"></small>`;
  element("photo-geometry").prepend(mix);
  const distance = mix.querySelector<HTMLInputElement>('[name="biome-radius"]')!;
  const rankingOnly = mix.querySelector<HTMLInputElement>('[name="biome-ranking-only"]')!;
  const rules = mix.querySelector(".biome-rules")!;
  const ruleSearch = mix.querySelector<HTMLInputElement>(".biome-rule-search")!;
  const ruleGroups=new Map<string,HTMLElement>();
  const confidence = [...biomeRegistry].sort((a,b)=>a.category.localeCompare(b.category)||a.label.localeCompare(b.label)).map(biome=>{
    let group=ruleGroups.get(biome.category);
    if(!group) {
      const section=document.createElement("section");
      section.className="biome-rule-category";
      const heading=document.createElement("h4");
      heading.textContent=biome.category;
      const entries=document.createElement("div");
      entries.className="biome-rule-options";
      section.append(heading,entries);
      rules.append(section);
      ruleGroups.set(biome.category,section);
      group=section;
    }
    const label=document.createElement("label");
    label.dataset.dimension=biome.dimension;
    label.dataset.category=biome.category;
    label.dataset.search=`${biome.key} ${biome.label} ${biome.category}`.toLocaleLowerCase();
    label.style.setProperty("--biome-color",biome.color);
    label.append(document.createTextNode(biome.label));
    const select=document.createElement("select");
    for(const [text,weight] of [["Unknown","0"],["Required nearby","5"],["Probably nearby","2"],["Unlikely nearby","-2"],["Exclude nearby","-5"]]) select.add(new Option(text,weight));
    const note=document.createElement("small");
    note.hidden=true;
    label.append(select,note);
    group.querySelector(".biome-rule-options")!.append(label);
    return {id:biome.id,name:biome.label,select,biome,label,note};
  });
  function refreshBiomeRules() {
    const dimensions=new Set(Array.from(areaForm.querySelectorAll<HTMLInputElement>('[name="area-dimension"]:checked'),box=>box.value));
    if(!dimensions.size)dimensions.add("overworld");
    const query=ruleSearch.value.trim().toLocaleLowerCase();
    const version=String((worldForm.elements.namedItem("versions") as HTMLSelectElement).value);
    for(const entry of confidence) {
      const visible=dimensions.has(entry.biome.dimension)&&entry.label.dataset.search!.includes(query);
      entry.label.hidden=!visible;
      const unavailable=!biomeAvailableInVersion(entry.biome,version);
      entry.select.disabled=unavailable;
      if((unavailable||!dimensions.has(entry.biome.dimension))&&Number(entry.select.value)!==0)entry.select.value="0";
      entry.label.classList.toggle("biome-unavailable",unavailable);
      entry.note.textContent=biomeUnavailableReason(entry.biome,version);
      entry.note.hidden=!unavailable;
    }
    for(const group of ruleGroups.values())
      group.hidden=!group.querySelector(".biome-rule-options")!.querySelector("label:not([hidden])");
  }
  ruleSearch.addEventListener("input",refreshBiomeRules);
  areaForm.addEventListener("change",event=>{
    if((event.target as HTMLElement).matches('[name="area-dimension"]')) {
      refreshBiomeRules();
      renderScreenshots();
    }
  });
  worldForm.addEventListener("change",event=>{
    refreshBiomeRules();
    if((event.target as HTMLElement).id==="versions")renderScreenshots();
  });
  refreshBiomeRules();
  function updateMix() {
    const visible = new Set(photoClues());
    const include:string[]=[], exclude:string[]=[];
    const strict = !rankingOnly.checked;
    for (const {id,name,select} of confidence) {
      select.options[0].text = visible.has(id) ? "Use screenshot label" : "Unknown";
      select.options[1].text = strict ? "Required nearby" : "Definitely nearby";
      select.options[4].text = strict ? "Exclude nearby" : "Definitely absent";
      const w=Number(select.value);
      if (w===5 || (!w && visible.has(id))) include.push(name);
      if (w===-5) exclude.push(name);
    }
    mix.querySelector('[role="status"]')!.textContent = strict
      ? [include.length ? "Required — "+include.join(", ") : "", exclude.length ? "Excluded — "+exclude.join(", ") : ""].filter(Boolean).join(" · ") || "No strict biome rules selected."
      : "All clues affect ranking only. No pins will be filtered by biome.";
  }
  mix.addEventListener("change",updateMix);
  updateMix();

  let current = 0;
  let furthest = 0;
  let revision = 0;
  let libraryVersion = 0;
  let draftOpen = false;
  let snapshot: SearchSnapshot | undefined;
  let savedId: string | undefined;
  let lastSavedName = "";
  let savingRevision: number | undefined;

  function selectView(inWizard: boolean) {
    home.hidden = inWizard;
    wizard.hidden = !inWizard;
    wizardNav.hidden = !draftOpen;
    const activeNav = inWizard ? wizardNav : savedNav;
    const inactiveNav = inWizard ? savedNav : wizardNav;
    activeNav.setAttribute("aria-current", "page");
    inactiveNav.removeAttribute("aria-current");
    window.scrollTo(0, 0);
  }

  function isCamera() {
    return new FormData(modeForm).get("search-modes") === "camera";
  }

  function showStep(index: number) {
    const photos = photoMode();
    element("screenshot-instructions").textContent = photos
      ? "Add at least two views of the same area. Biome labels are optional. Use uncropped frames."
      : "Optional references. Saved searches keep the filenames.";
    element("area-instructions").textContent = photos
      ? "Automatic terrain matching uses all readable views. Set biome rules to shortlist matching areas before fitting the cameras."
      : "Choose a biome and search a local square or expand outward from the origin.";
    areaForm.querySelectorAll<HTMLElement>(".manual-biome").forEach(label => { label.hidden = photos; });
    element("photo-coast-options").hidden = !photos;
    element("photo-depth-options").hidden = !photos;
    const geometry = element<HTMLFieldSetElement>("photo-geometry");
    geometry.hidden = geometry.disabled = !photos;
    if (index === 2) renderScreenshots();
    if (index === 3) updateMix();
    current = index;
    furthest = Math.max(furthest, index);
    selectView(true);
    const cameraMode = isCamera();
    const visible = cameraMode && index === 1 ? cameraPanel : panels[index];
    panels.forEach((panel) => { panel.hidden = panel !== visible; });
    cameraPanel.hidden = cameraPanel !== visible;
    updateProgress();
    visible.querySelector("h2")?.focus({ preventScroll: true });
  }

  function updateProgress() {
    const cameraMode = isCamera();
    cameraLabel.textContent = cameraMode ? "Camera setup" : "World";
    progress[0].closest("ol")!.classList.toggle("camera-progress", cameraMode);
    progress.forEach((button, i) => {
      button.parentElement!.hidden = cameraMode && i > 1;
      const active = i === current;
      const complete = i < furthest && !active;
      button.disabled = i > furthest || active;
      if (active) button.setAttribute("aria-current", "step");
      else button.removeAttribute("aria-current");
      button.parentElement!.classList.toggle("step-complete", complete);
      button.parentElement!.classList.toggle("step-reached", i <= current);
      button.querySelector(".step-dot")!.textContent = complete ? "✓" : String(i + 1);
    });
  }

  async function showHome() {
    selectView(false);
    home.querySelector("h1")?.focus({ preventScroll: true });
    const loadVersion = ++libraryVersion;
    libraryStatus.textContent = "Loading saved searches…";
    library.replaceChildren();
    libraryEmpty.hidden = true;

    try {
      const entries = await invoke<SavedSearchSummary[]>("list_saved_searches");
      if (loadVersion !== libraryVersion) return;
      libraryStatus.textContent = "";
      libraryEmpty.hidden = entries.length > 0;
      for (const entry of entries) {
        const item = document.createElement("li");
        const button = document.createElement("button");
        button.type = "button";
        const title = document.createElement("strong");
        title.textContent = entry.name;
        const date = document.createElement("small");
        date.textContent = new Date(entry.savedAt * 1000).toLocaleString();
        button.append(title, date);
        button.addEventListener("click", async () => {
          button.disabled = true;
          const previousRevision = revision;
          try {
            const saved = await invoke<SavedSearch>("load_saved_search", { id: entry.id });
            if (loadVersion !== libraryVersion || previousRevision !== revision || home.hidden) return;
            openSaved(saved);
          } catch (error) {
            if (loadVersion === libraryVersion) libraryStatus.textContent = `Could not open search. ${error}`;
          } finally {
            button.disabled = false;
          }
        });
        item.append(button);
        library.append(item);
      }
    } catch (error) {
      if (loadVersion === libraryVersion) libraryStatus.textContent = `Could not load searches. ${error}`;
    }
  }

  function resetResult() {
    revision++;
    snapshot = undefined;
    returnToArea.hidden = true;
    area.invalidateMap();
    furthest = Math.min(furthest, current);
    if (searching) void invoke("cancel_area_search").catch(() => undefined);
    findButton.disabled = searching;
    saveButton.disabled = false;
    finishButton.disabled = false;
    areaStatus.textContent = "";
    saveStatus.textContent = "";
    updateProgress();
  }

  function newSearch() {
    current = 0;
    furthest = 0;
    resetResult();
    modeForm.reset();
    returnToArea.hidden = true;
    camera.reset();
    worldForm.reset();
    areaForm.reset();
    mix.querySelector("details")!.open=false;
    area.syncRange();
    attachments.length = 0;
    screenshotInput.value = "";
    renderScreenshots();
    searchName.value = "";
    savedId = undefined;
    lastSavedName = "";
    saveButton.textContent = "Save search";
    finishButton.textContent = "Finish without saving";
    draftOpen = true;
    showStep(0);
  }

  function openSaved(saved: SavedSearch) {
    resetResult();
    draftOpen = true;
    snapshot = saved.snapshot;
    savedId = saved.id;
    lastSavedName = saved.name;
    modeForm.querySelector<HTMLInputElement>(snapshot.mode === "photos" ? "[value='photos']" : "[value='area']")!.checked = true;
    camera.reset();
    area.restoreRequest(snapshot.request);
    for (const {id,select} of confidence) { const w=snapshot.request.clues?.find(c=>c[0]===id)?.[1];select.value=String(w===3?0:w??0); }
    attachments.splice(0, attachments.length, ...snapshot.screenshotNames.map((name, i) => ({ name, biome: snapshot?.screenshotBiomes?.[i] ?? undefined })));
    screenshotInput.value = "";
    renderScreenshots();
    showDiagnostics(element("photo-diagnostics"));
    area.render(snapshot.request, snapshot.result, snapshot.viewLabels);
    searchName.value = saved.name;
    saveButton.textContent = "Saved";
    finishButton.textContent = "Done";
    saveButton.disabled = true;
    saveStatus.textContent = "Opened from Saved searches.";
    showStep(resultsStep);
  }

  function renderScreenshots() {
    screenshots.replaceChildren();
    previewUrls.splice(0).forEach(url => URL.revokeObjectURL(url));
    element("screenshot-status").textContent = "";
    attachments.forEach((attachment, index) => {
      const item = document.createElement("li");
      const name = document.createElement("span");
      name.textContent = attachment.file ? attachment.name : `${attachment.name} (name only)`;
      const removeButton = document.createElement("button");
      removeButton.type = "button";
      removeButton.textContent = "Remove";
      removeButton.setAttribute("aria-label", `Remove ${attachment.name}`);
      removeButton.addEventListener("click", () => {
        attachments.splice(index, 1);
        resetResult();
        renderScreenshots();
      });
      item.append(name);
      if (photoMode()) {
        if (attachment.file) {
          const preview = document.createElement("img");
          const url = URL.createObjectURL(attachment.file);
          previewUrls.push(url);
          preview.src = url;
          preview.alt = `Preview of ${attachment.name}`;
          preview.className = "screenshot-preview";
          item.append(preview);
          const review = document.createElement("details");
          const title = document.createElement("summary");
          title.textContent = "Review skyline and blocks";
          review.append(title);
          review.addEventListener("toggle", () => {
            if (review.open && review.children.length === 1 && attachment.file) {
              const mask = attachment.excluded ??= new Set<number>();
              const file = attachment.file;
              void reviewFrame(file, review, mask, resetResult, () => {
                modeForm.querySelector<HTMLInputElement>("[value='camera']")!.checked = true;
                camera.reset();
                returnToArea.hidden = false;
                showStep(1);
                void camera.openFile(file);
              });
            }
          });
          item.append(review);
        }
        const label=document.createElement("label");
        const search=document.createElement("input");
        search.type="search";
        search.placeholder="Search biome";
        search.setAttribute("aria-label","Search visible biome clue");
        const select = document.createElement("select");
        select.add(new Option("No biome clue (use skyline)", ""));
        const dimensions=[...areaForm.querySelectorAll<HTMLInputElement>('[name="area-dimension"]:checked')].map(box=>box.value);
        const activeDimensions=new Set(dimensions.length?dimensions:["overworld"]);
        const version=String((worldForm.elements.namedItem("versions") as HTMLSelectElement).value);
        const selectedDimensions=(["overworld","nether","end"] as const).filter(dimension=>activeDimensions.has(dimension));
        const selectedBiome=biomeRegistry.find(biome=>biome.id===attachment.biome);
        if(selectedBiome&&!activeDimensions.has(selectedBiome.dimension))attachment.biome=undefined;
        const filtered=biomesForDimensions(selectedDimensions);
        for(const category of [...new Set(filtered.map(biome=>biome.category))]) {
          const group=document.createElement("optgroup");
          group.label=category;
          for(const biome of filtered.filter(entry=>entry.category===category)) {
            const unavailable=!biomeAvailableInVersion(biome,version);
            const reason=biomeUnavailableReason(biome,version);
            const option=new Option(`● ${biome.label}${unavailable?` (${reason})`:""}`,String(biome.id));
            option.disabled=unavailable;
            option.style.color=biome.color;
            group.append(option);
          }
          select.append(group);
        }
        select.value = String(attachment.biome ?? "");
        search.addEventListener("input",()=>{
          const query=search.value.trim().toLocaleLowerCase();
          for(const option of [...select.options]) {
            if(!option.value)continue;
            option.hidden=!option.text.toLocaleLowerCase().includes(query);
          }
          for(const group of [...select.querySelectorAll("optgroup")]) {
            group.hidden=[...group.children].every(option=>(option as HTMLOptionElement).hidden);
          }
        });
        select.addEventListener("change", () => {
          attachment.biome = select.value === "" ? undefined : Number(select.value);
          element("screenshot-status").textContent = "";
          resetResult();
        });
        label.append("Visible biome (required unless overridden in biome filters) ", search, select);
        item.append(label);
      }
      item.append(removeButton);
      screenshots.append(item);
    });
  }

  for (const id of ["saved-nav", "home-brand"]) {
    element(id).addEventListener("click", () => void showHome());
  }
  wizardNav.addEventListener("click", () => showStep(current));
  for (const id of ["new-search", "empty-new-search"]) {
    element(id).addEventListener("click", newSearch);
  }
  finishButton.addEventListener("click", () => {
    resetResult();
    attachments.length = 0;
    screenshotInput.value = "";
    renderScreenshots();
    current = 0;
    furthest = 0;
    draftOpen = false;
    void showHome();
  });
  progress.forEach((button, i) => button.addEventListener("click", () => {
    if (i <= furthest) showStep(i);
  }));
  element("wizard-back").addEventListener("click", () => {
    if (current === 0) void showHome();
    else showStep(current - 1);
  });

  modeForm.addEventListener("change", resetResult);
  modeForm.addEventListener("submit", (event) => {
    event.preventDefault();
    showStep(1);
  });
  worldForm.addEventListener("input", resetResult);
  worldForm.addEventListener("submit", (event) => {
    event.preventDefault();
    showStep(2);
  });
  function checkPhotoClues() {
    if (!photoMode() || attachments.length >= 2) return true;
    showStep(2);
    element("screenshot-status").textContent = "Add at least two views before searching.";
    return false;
  }
  element("screenshots-continue").addEventListener("click", () => {
    if (checkPhotoClues()) showStep(3);
  });
  element("choose-files").addEventListener("click", () => screenshotInput.click());
  screenshotInput.addEventListener("change", () => {
    const files = Array.from(screenshotInput.files ?? []);
    if (!files.length) return;
    attachments.push(...files.map((file) => ({ name: file.name, file })));
    screenshotInput.value = "";
    resetResult();
    renderScreenshots();
  });

  element("search-map-center").addEventListener("click", () => {
    const center = area.currentMapCenter();
    const range = areaForm.elements.namedItem("radius") as HTMLSelectElement;
    if (Number(range.value) >= 12_000_000) {
      range.value = "2048";
      area.syncRange();
    }
    (areaForm.elements.namedItem("world-scan-distance") as HTMLSelectElement).value = "";
    area.syncRange();
    const radius = Number(range.value);
    const limit = 30_000_000 - radius;
    const clamp = (value: number) => Math.min(limit, Math.max(-limit, value));
    (areaForm.elements.namedItem("center-x") as HTMLInputElement).value = String(clamp(center.x));
    (areaForm.elements.namedItem("center-z") as HTMLInputElement).value = String(clamp(center.z));
    showStep(3);
    resetResult();
    areaStatus.textContent = "Search center updated from the map.";
  });
  areaForm.addEventListener("input", resetResult);
  areaForm.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (!worldForm.checkValidity()) {
      showStep(1);
      worldForm.reportValidity();
      return;
    }
    if (!checkPhotoClues()) return;
    if (photoMode() && !attachments.some(view => view.file)) {
      areaStatus.textContent = "Reattach frames to recompute the skyline. Saved searches only store measurements.";
      return;
    }
    if (searching) return;
    const request = area.readRequest();
    if (!request.quadrants) { areaStatus.textContent = "Select at least one quadrant."; return; }
    if (!request.candidateDimensions?.length) { areaStatus.textContent = "Select at least one dimension."; return; }
    if (photoMode()) {
      if(request.candidateDimensions?.some(dimension=>dimension!=="overworld")) {
        areaStatus.textContent="Screenshot height verification currently supports the Overworld only. Use biome and structure clues for Nether or End searches.";
        return;
      }
      request.primary=-1;
      request.nearby=null;
      const weights=new Map(photoClues().map(id=>[id,3]));
      for(const {id,select} of confidence) if(Number(select.value)) weights.set(id,Number(select.value));
      request.clues=[...weights];
      if (!rankingOnly.checked && Number(distance.value) && request.clues.some(([,w])=>w===3 || Math.abs(w)===5))
        request.biomeRadius=Number(distance.value);
      const options = new FormData(areaForm);
      request.fov = Number(options.get("area-fov"));
      request.vanilla = options.get("photo-depth") === "vanilla";
      request.deepSearch = options.get("photo-depth") !== "quick";
      if (options.get("separation")) request.separation = Number(options.get("separation"));
      const coast = new FormData(areaForm).get("photo-coast");
      if (coast === "mostly_land" || coast === "water_surrounds") request.photoCoast = coast;
    }
    const border = request.worldScanDistance !== undefined || request.radius >= 12_000_000;
    if (!border && snapshot?.result.surface && JSON.stringify(snapshot.request) === JSON.stringify(request)) {
      showStep(resultsStep);
      return;
    }
    const run = ++revision;
    let poll:number|undefined;
    searching = true;
    clearBorder.disabled = true;
    pauseRequested = false;
    cancelArea.hidden = false;
    findButton.disabled = true;
    areaStatus.textContent = "Sampling the seeded world…";

    try {
      let report;
      if (photoMode()) {
        const ai = new FormData(areaForm).get("analysis")==="ai";
        report = await inspectViews(attachments, undefined, request.fov, ai, n=>{
          if(run!==revision)return false;
          areaStatus.textContent = `${ai?"Local AI":"Pixel analysis"} · frame ${n} of ${attachments.length}`;
          return true;
        });
        if (run !== revision) return;
        const { readings } = report;
        request.features = readings.map(r=>r.features);
        request.surfaces = readings.map(r=>r.surfaces);
        request.sceneFeatures = readings.map(r=>r.sceneFeatures);
        if (!readings.length) throw new Error("No usable frames. Check the skyline masks.");
        if (request.deepSearch) {
          request.waterMasks=readings.map(r=>r.waterMask);
        }
        if (border && request.deepSearch) {
          if (report.labels.length !== readings.length || report.views.some(v=>!v.reading))
            throw new Error("Global verification needs a usable skyline in every frame. Review masks or remove unreadable views.");
        }
        request.aspects = readings.map(reading => reading.aspect);
        if (request.separation !== undefined && report.labels.length !== 2)
          throw new Error("Distance needs exactly two usable skylines. Clear the distance or review the frames.");
        request.photoRelief = readings.map(reading => reading.relief);
        request.photoProfiles = readings.map(reading => reading.profile);
      }
      areaStatus.textContent="Matching terrain…";
      if (request.vanilla) areaStatus.textContent = "Generating Java terrain locally. This may take several minutes…";
      const seeds=[request.seed,...(request.candidateSeeds ?? [])];
      if(new Set(seeds).size!==seeds.length)throw new Error("Candidate seed list contains a duplicate seed.");
      const dimensions=request.candidateDimensions;
      if(seeds.length>17||dimensions.length>3)throw new Error("Search at most 17 seeds across the three supported dimensions.");
      const variants=seeds.flatMap(seed=>dimensions.map(dimension=>({seed,dimension})));
      const groups:SearchGroup[]=[];
      let totalDone=0,totalTiles=0,totalDeep=0;
      let firstResult:SearchResult|undefined;
      for(const [index,variant] of variants.entries()) {
        const job={...request,seed:variant.seed,dimension:variant.dimension,
          candidateSeeds:[],candidateDimensions:[variant.dimension],
          checkpointNamespace:variants.length>1?`${variant.dimension}-${variant.seed}`:undefined};
        areaStatus.textContent=`Search ${index+1} of ${variants.length} · seed ${variant.seed} · ${variant.dimension}`;
        if(poll!==undefined){window.clearInterval(poll);poll=undefined;}
        const part=border ? await scanBorder(job,searchBiomes,
          () => run === revision, () => pauseRequested, (message,verifying) => {
            if (verifying) {
              poll=window.setInterval(()=>{
                void invoke<number>("verified_finalists").then(n=>{
                  if(run===revision && poll!==undefined)areaStatus.textContent=message+" · "+n+" checked";
                }).catch(()=>undefined);
              },1000);
            }
            pauseBorder.hidden=!!verifying;
            pauseBorder.disabled=false;
            areaStatus.textContent=`Search ${index+1}/${variants.length} · seed ${variant.seed} · ${variant.dimension} · ${message}`;
          }) : await searchBiomes({...job,checkpointNamespace:undefined});
        if(!part) {
          if(pauseRequested)break;
          if(run!==revision)return;
          throw new Error("Search stopped before a result was produced.");
        }
        firstResult ??= part;
        totalDone+=part.tilesDone ?? 0;
        totalTiles+=part.tilesTotal ?? 0;
        totalDeep+=part.deepChecked ?? 0;
        const candidates=part.candidates.map(candidate=>({...candidate,seed:variant.seed,dimension:variant.dimension}));
        groups.push({seed:variant.seed,dimension:variant.dimension,candidates});
        if(pauseRequested||run!==revision)break;
      }
      if (!firstResult) {
        if (run === revision) areaStatus.textContent = "Paused before the first tile finished. Start again to retry it.";
        return;
      }
      if (run !== revision) return;
      const limit=request.debugMode||request.topK===60?60:10;
      const combined=rankVariantCandidates(groups,limit);
      const result:SearchResult={
        ...firstResult,
        seed:request.seed,
        candidates:combined,
        groups,
        deepChecked:totalDeep,
        tilesDone:border?totalDone:undefined,
        tilesTotal:border?totalTiles:undefined,
        globalPool:undefined,
        origin:combined[0]?.position ?? firstResult.origin,
      };
      snapshot = {
        mode: String(new FormData(modeForm).get("search-modes")),
        request,
        result,
        viewLabels: report?.labels,
        screenshotNames: attachments.map(({ name }) => name),
        screenshotBiomes: attachments.map(({ biome }) => biome ?? null),
      };
      showDiagnostics(element("photo-diagnostics"), report);
      const files = report?.views.flatMap((view, i) => view.reading && usableProfile(view.reading.profile) ? [attachments[i]?.file] : []);
      area.render(request, result, report?.labels, (i,x,z) => {
        const file = files?.[i];
        if (!file) return;
        modeForm.querySelector<HTMLInputElement>("[value='camera']")!.checked = true;
        returnToArea.hidden = false;
        showStep(1);
        camera.verify(file,x,z,request.version,request.fov ?? 95);
      });
      if (!searchName.value.trim()) searchName.value = `${searchTitle(request)} · ${request.seed}`.slice(0, 100);
      saveButton.textContent = savedId ? "Save as new search" : "Save search";
      finishButton.textContent = "Finish without saving";
      saveButton.disabled = false;
      saveStatus.textContent = "";
      areaStatus.textContent = "";
      if (current === 3 && !wizard.hidden) showStep(resultsStep);
      else {
        furthest = resultsStep;
        updateProgress();
      }
    } catch (error) {
      if (run === revision) areaStatus.textContent = String(error);
    } finally {
      window.clearInterval(poll);
      poll=undefined;
      searching = false;
      pauseBorder.hidden = true;
      clearBorder.disabled = false;
      cancelArea.hidden = true;
      findButton.disabled = false;
      if (areaStatus.textContent === "Cancelling…") areaStatus.textContent = "Search cancelled.";
    }
  });

  searchName.addEventListener("input", () => {
    if (savingRevision === revision) return;
    saveButton.disabled = savedId !== undefined && searchName.value.trim() === lastSavedName;
    saveButton.textContent = saveButton.disabled ? "Saved" : savedId ? "Save as new search" : "Save search";
    finishButton.textContent = saveButton.disabled ? "Done" : "Finish without saving";
    saveStatus.textContent = "";
  });

  saveForm.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (saveButton.disabled || !snapshot) return;
    const run = revision;
    const name = searchName.value.trim();
    savingRevision = run;
    saveButton.disabled = true;
    finishButton.disabled = true;
    saveStatus.textContent = "Saving…";

    try {
      const entry = await invoke<SavedSearchSummary>("save_search", { name, snapshot });
      if (run !== revision) return;
      savedId = entry.id;
      lastSavedName = entry.name;
      saveButton.disabled = searchName.value.trim() === lastSavedName;
      saveButton.textContent = saveButton.disabled ? "Saved" : "Save as new search";
      finishButton.textContent = saveButton.disabled ? "Done" : "Finish without saving";
      saveStatus.textContent = "Saved to your library.";
      if (!home.hidden) void showHome();
    } catch (error) {
      if (run !== revision) return;
      saveStatus.textContent = `Could not save search. ${error}`;
      saveButton.disabled = false;
    } finally {
      if (savingRevision === run) {
        savingRevision = undefined;
        finishButton.disabled = false;
      }
    }
  });

  void showHome();
});
