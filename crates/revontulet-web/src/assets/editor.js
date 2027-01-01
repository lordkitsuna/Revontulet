// Dragging, and sending what the user did to the server, which draws everything.
"use strict";

const $ = (selector, from = document) => from.querySelector(selector);
const all = (selector, from = document) => [...from.querySelectorAll(selector)];
const work = $("#work");
const page = document.body.dataset;
const undone = { back: [], forward: [] };
let saved = text();
let checking;

// The text that the boxes show. What is being typed below them is not in it yet.
function text() {
  return $("#text").defaultValue;
}

function selected() {
  return $(".box.selected");
}

async function ask(path, options) {
  const answer = await fetch(path, options).catch((error) => {
    if (error.name === "AbortError") throw error;
    throw new Error("The server does not answer. Is it still running?");
  });
  $("#logged-out").hidden = answer.status !== 401;
  return answer;
}

function send(path, fields, signal) {
  return ask(path, { method: "POST", body: new URLSearchParams(fields), signal });
}

function tell(message) {
  const notice = $("#notice");
  notice.textContent = message;
  notice.hidden = !message;
  clearTimeout(tell.timer);
  tell.timer = setTimeout(() => (notice.hidden = true), 8000);
}

addEventListener("unhandledrejection", (event) => {
  const { reason } = event;
  // Given up for a newer one.
  if (reason?.name === "AbortError") event.preventDefault();
  else tell(reason?.message ?? String(reason));
});

// Edits go one after another, as each starts from the text that the last one gave. Each redraw
// numbers the boxes anew, so those that wait get the new numbers, or go with their box.
const waiting = [];
let isSending = false;
let isRedrawing = false;
let isHeld = false;

addEventListener("pointerdown", () => (isHeld = true), true);
for (const name of ["pointerup", "pointercancel", "dragend", "blur"]) {
  addEventListener(name, (event) => {
    // Fields lose the focus too, and that as soon as something else is pressed.
    if (name === "blur" && event.target !== window) return;
    // After what that leads to, such as a click.
    setTimeout(() => (isHeld = false));
  }, true);
}
// Some browsers do not say when a scroll bar is let go.
addEventListener("pointermove", (event) => event.buttons || (isHeld = false), true);
let whenDone = [];
let hasFailed = false;

function edit(fields) {
  waiting.push(fields);
  sendAll();
}

// Takes over what is being typed, and waits until all edits are drawn. Gives `false` if one was
// not done.
function settled() {
  take(document.activeElement);
  return new Promise((done) => (isSending ? whenDone.push(done) : done(true)));
}

async function sendAll() {
  if (isSending) return;
  isSending = true;
  hasFailed = false;
  try {
    while (waiting.length) await sendOne(waiting.shift());
  } catch (error) {
    fail(error.message);
  }
  isSending = false;
  whenDone.forEach((done) => done(!hasFailed));
  whenDone = [];
}

// What was typed stays, and is sent again with the next try.
function fail(message) {
  hasFailed = true;
  waiting.length = 0;
  for (const field of all("[data-sent]", work)) delete field.dataset.sent;
  tell(`That was not done: ${message}`);
}

async function sendOne({ undo, ...fields }) {
  const before = text();
  const [from, to] = undo === "forward" ? [undone.forward, undone.back] : [undone.back, undone.forward];
  if (undo) {
    if (!from.length) return;
    fields = { action: "", text: from.at(-1) };
  }
  const now = selected()?.dataset.box ?? "";
  const answer = await send("/edit", { text: before, selected: now, ...fields });
  if (!answer.ok) return fail(await answer.text());
  const html = await answer.text();
  // A box or button that is held has to stay until it is let go. What that does then waits, and
  // gets the new numbers below.
  while (isHeld) await new Promise((done) => setTimeout(done, 10));
  redraw(html, "text" in fields);
  if (undo) {
    from.pop();
    to.push(before);
  } else if (text() !== before) {
    undone.back.push(before);
    undone.forward = [];
  }
  clearTimeout(checking);
  checking = setTimeout(check, 700);
}

function redraw(html, isOtherText) {
  const canvas = $("#canvas");
  const [left, top] = [canvas.scrollLeft, canvas.scrollTop];
  const isOpen = $("#text-view").open;
  const typed = $("#text");
  const [wasText, textNow] = [typed.defaultValue, typed.value];
  // What somebody is typing into goes on in the new form, if that is for the same box.
  const old = document.activeElement?.closest("#work") && document.activeElement;
  const form = old?.closest("form")?.dataset.box;
  // Taking a field away counts as leaving it, but it goes on below.
  isRedrawing = true;
  work.innerHTML = html;
  isRedrawing = false;
  $("#canvas").scrollTo(left, top);
  $("#text-view").open = isOpen;
  const before = ($("#sheet")?.dataset.before ?? "").split(" ").filter(Boolean);
  const renumber = (id) => {
    if (!id || (!before.length && !isOtherText)) return id;
    const place = before.indexOf(String(id));
    return place < 0 ? undefined : String(place + 1);
  };
  for (const action of [...waiting]) {
    for (const name of ["box", "from"]) {
      if (action[name] === undefined) continue;
      action[name] = renumber(action[name]);
      if (action[name] !== undefined) continue;
      if (waiting.includes(action)) waiting.splice(waiting.indexOf(action), 1);
      tell("A change was left out, as its node is gone.");
    }
    if (action.selected !== undefined) action.selected = renumber(action.selected) ?? "";
  }
  if (textNow !== wasText && !isOtherText) $("#text").value = textNow;
  if (!old) return;
  const isSame = form === undefined || renumber(form) === $("#settings form")?.dataset.box;
  const again = old.id ? document.getElementById(old.id)
    : old.name && isSame ? $(`[name="${old.name}"]`)
    : old.dataset.wire !== undefined && isSame ? $(`[data-wire="${old.dataset.wire}"]`)
    : old.matches(".box") ? $(`.box[data-box="${renumber(old.dataset.box)}"]`) : null;
  again?.focus({ preventScroll: true });
  if (again?.matches("input") && old.value !== old.dataset.sent && old.value !== old.defaultValue) {
    again.value = old.value;
  }
  if (again?.matches("textarea, input[type=text]")) {
    again.setSelectionRange(old.selectionStart, old.selectionEnd);
  } else if (again?.matches("input[type=number]")) {
    // Fields for numbers do not tell where the cursor is. Typing goes on at the end.
    again.type = "text";
    again.setSelectionRange(again.value.length, again.value.length);
    again.type = "number";
  }
}

// Sends what was typed into a field, once.
function take(field) {
  if (!field?.closest("#work") || !field.matches("input, select, textarea")) return;
  if (field.id === "text") {
    if (field.value !== field.defaultValue) edit({ text: field.value, action: "", selected: "" });
    return;
  }
  const box = field.closest("form")?.dataset.box;
  if (field.dataset.wire !== undefined) {
    const action = field.value ? "wire" : "unwire";
    return edit({ action, box, input: field.dataset.wire, ...(field.value && { from: field.value }) });
  }
  const isChanged = field.matches("select") || field.value !== field.defaultValue;
  if (!isChanged || field.value === field.dataset.sent) return;
  field.dataset.sent = field.value;
  edit({ action: "set", box, [field.name]: field.value });
}

work.addEventListener("change", (event) => take(event.target));
work.addEventListener("focusout", (event) => {
  if (!isRedrawing && event.target.matches("input, textarea")) take(event.target);
});
work.addEventListener("submit", (event) => event.preventDefault());

async function check() {
  const asked = text();
  if (!asked.trim()) return;
  check.last?.abort();
  check.last = new AbortController();
  const answer = await send("/check", { text: asked, file: page.file }, check.last.signal);
  if (asked !== text() || answer.status === 401) return;
  const message = answer.status === 204 ? "" : await answer.text();
  $("#problem").textContent = message;
  $("#problem").className = message ? "refusal" : "";
  // The line can be that of a name or of a way back, which belong to the box below them.
  const line = Number(answer.headers.get("x-line"));
  const boxes = all(".box").sort((one, two) => one.dataset.line - two.dataset.line);
  const found = line && (boxes.find((box) => Number(box.dataset.line) >= line) ?? boxes.at(-1));
  for (const box of boxes) box.classList.toggle("wrong", box === found);
}

// The picture after a step, or `null` with the reason in the page.
async function look(line, frame) {
  const fields = { text: text(), file: page.file, line, frame };
  const answer = await send("/picture", fields, pictures.last.signal);
  if (!answer.ok) return { problem: await answer.text() };
  const header = (name) => answer.headers.get(name);
  return {
    url: URL.createObjectURL(await answer.blob()),
    frame: Number(header("x-frame")),
    last: Number(header("x-frame-count")) - 1,
    size: header("x-size"),
  };
}

const pictures = { after: null, before: null, turn: 0, last: null };

async function show() {
  const turn = ++pictures.turn;
  pictures.last?.abort();
  pictures.last = new AbortController();
  if (!(await settled()) || turn !== pictures.turn) return;
  const box = selected();
  if (!box) return tell("Select a node first.");
  const before = $(`.box[data-box="${box.dataset.before}"]`)?.dataset.line;
  const name = $(".head", box).textContent.trim();
  const words = $("#preview-text");
  words.textContent = "Making the picture…";
  const after = await look(box.dataset.line, $("#frame").value).catch((error) => ({ problem: error.message }));
  if (turn !== pictures.turn) return;
  for (const which of ["after", "before"]) {
    if (pictures[which]) URL.revokeObjectURL(pictures[which]);
    pictures[which] = null;
  }
  $("#picture").hidden = !after.url;
  $("#before").disabled = true;
  $("#before").ariaPressed = "false";
  words.textContent = after.problem ?? `After ${name}, ${after.size}`;
  if (!after.url) return;
  $("#picture").src = pictures.after = after.url;
  $("#frame").max = after.last;
  $("#frame").value = after.frame;
  $("#frame-number").textContent = `frame ${after.frame} of ${after.last}`;
  if (!before) return;
  const without = await look(before, after.frame);
  if (turn !== pictures.turn || !without.url) return;
  pictures.before = without.url;
  $("#before").disabled = false;
}

$("#before").addEventListener("click", ({ currentTarget: button }) => {
  const isBefore = button.ariaPressed !== "true";
  button.ariaPressed = String(isBefore);
  $("#picture").src = isBefore ? pictures.before : pictures.after;
});
$("#frame").addEventListener("change", show);

async function save(asNew) {
  if (!(await settled())) return;
  const { file, seen } = page;
  let name = file;
  if (asNew || !file) {
    name = prompt("The name of the workflow file:", file || "my.workflow");
    if (!name) return;
    if (!name.endsWith(".workflow")) name += ".workflow";
  }
  const fields = { text: text(), file, as: name, seen };
  let answer = await send("/save", fields);
  if (answer.status === 409) {
    if (!confirm(await answer.text())) return;
    answer = await send("/save", { ...fields, replace: "yes" });
  }
  const said = await answer.text();
  if (!answer.ok) return tell(said);
  saved = fields.text;
  page.file = said;
  page.seen = answer.headers.get("x-seen");
  $("#name").textContent = said.split(/[\\/]/).pop();
  history.replaceState(null, "", "/?file=" + encodeURIComponent(said));
  const isElsewhere = answer.headers.get("x-elsewhere") === "yes";
  tell(isElsewhere ? "Saved. The names of files count from that folder now." : "Saved.");
  check();
}

// Shows a list of files, and gives the chosen one to `take`.
async function choose(kind, take) {
  const dialog = $("#files");
  const list = async (folder) => {
    const query = new URLSearchParams({ kind, folder, file: page.file });
    const answer = await ask("/files?" + query);
    if (!answer.ok) return tell(await answer.text());
    dialog.innerHTML = await answer.text();
  };
  dialog.onclick = (event) => {
    const { folder, path } = event.target.closest("button")?.dataset ?? {};
    if (folder) list(folder);
    if (path) {
      dialog.close();
      take(path, $("ul", dialog).dataset.folder);
    }
  };
  await list("");
  if (!dialog.open) dialog.showModal();
}

const actions = {
  undo: () => edit({ undo: "back" }),
  redo: () => edit({ undo: "forward" }),
  tidy: () => edit({ action: "tidy" }),
  save: () => save(false),
  "save-as": () => save(true),
  look: show,
  remove: () => selected() && edit({ action: "remove", box: selected().dataset.box }),
  // Leaving the text has taken it over already.
  "apply-text": () => take($("#text")),
  open: () => choose("workflow", (path) => (location.href = "/?file=" + encodeURIComponent(path))),
  browse: async (button) => {
    const { name } = $("input", button.parentElement);
    if (!(await settled())) return;
    choose("video", (path) => {
      const input = $(`#settings [name="${name}"]`);
      if (!input) return;
      input.value = path;
      take(input);
    });
  },
  run: async () => {
    if (!(await settled())) return;
    const answer = await send("/run", { text: text(), file: page.file });
    const said = await answer.text();
    if (answer.ok) $("#jobs").innerHTML = said;
    else tell(said);
  },
};

document.addEventListener("click", async (event) => {
  const button = event.target.closest("button");
  if (button?.dataset.do) return actions[button.dataset.do](button);
  if (button?.dataset.step) return edit({ action: "add", step: button.dataset.step });
  if (button?.dataset.job) {
    const answer = await send("/jobs/stop", { job: button.dataset.job });
    if (answer.ok) $("#jobs").innerHTML = await answer.text();
    return;
  }
  if (button?.dataset.unwire) {
    const { unwire: input, from } = button.dataset;
    return edit({ action: "unwire", box: button.closest("form").dataset.box, input, from });
  }
  const wire = event.target.closest("#wires path")?.dataset;
  if (wire?.to) edit({ action: "unwire", box: wire.to, input: wire.input, from: wire.from });
});

document.addEventListener("keydown", (event) => {
  if (event.target.closest("input, textarea, select")) return;
  const key = event.key.toLowerCase();
  const box = event.target.closest(".box");
  if (key === "delete") actions.remove();
  else if (key === "enter" && box) edit({ action: "", selected: box.dataset.box });
  else if (!event.ctrlKey && !event.metaKey) return;
  else if (key === "z") event.shiftKey ? actions.redo() : actions.undo();
  else if (key === "y") actions.redo();
  else if (key === "s") actions.save();
  else return;
  event.preventDefault();
});

// The same as `curve` in `boxes.rs`.
function curve(from, to) {
  const bend = Math.max(30, Math.abs(to.x - from.x) / 2);
  return `M${from.x} ${from.y}C${from.x + bend} ${from.y} ${to.x - bend} ${to.y} ${to.x} ${to.y}`;
}

function onSheet(event) {
  const sheet = $("#sheet").getBoundingClientRect();
  return { x: event.clientX - sheet.left, y: event.clientY - sheet.top };
}

function middle(dot) {
  const place = dot.getBoundingClientRect();
  return onSheet({ clientX: place.left + place.width / 2, clientY: place.top + place.height / 2 });
}

function drawWires() {
  for (const wire of document.querySelectorAll("#wires path[data-to]")) {
    const { from, to, input } = wire.dataset;
    const start = $(`.box[data-box="${from}"] .dot.out`);
    const end = $(`.box[data-box="${to}"] .dot.in[data-input="${input}"]`);
    wire.setAttribute("d", curve(middle(start), middle(end)));
  }
}

work.addEventListener("pointerdown", (event) => {
  const box = event.target.closest(".box");
  if (!box || event.button) return;
  // That keeps texts from being selected, but also from being left.
  event.preventDefault();
  document.activeElement?.blur();
  const start = onSheet(event);
  const out = event.target.closest(".dot.out");
  if (out) return dragWire(box, middle(out));
  const [left, top] = [box.offsetLeft, box.offsetTop];
  let moved = false;
  const move = (event) => {
    const now = onSheet(event);
    moved ||= Math.hypot(now.x - start.x, now.y - start.y) > 4;
    if (!moved) return;
    box.style.left = Math.max(0, left + now.x - start.x) + "px";
    box.style.top = Math.max(0, top + now.y - start.y) + "px";
    drawWires();
  };
  drag(move, () => {
    const id = box.dataset.box;
    if (moved) edit({ action: "move", box: id, right: box.offsetLeft, down: box.offsetTop });
    else edit({ action: "", selected: id });
  });
});

function dragWire(box, start) {
  const wire = document.createElementNS("http://www.w3.org/2000/svg", "path");
  $("#wires").append(wire);
  drag((event) => wire.setAttribute("d", curve(start, onSheet(event))), (event) => {
    wire.remove();
    const target = document.elementFromPoint(event.clientX, event.clientY);
    const other = target?.closest(".box");
    if (!other || other === box) return;
    // Anywhere else on the box means the clip that it works on.
    const input = (target.closest(".row") ?? target).querySelector?.(".dot.in") ?? target;
    const fields = { from: box.dataset.box, box: other.dataset.box, input: input.dataset.input ?? "" };
    edit({ action: "wire", ...fields });
  });
}

function drag(move, done) {
  const end = new AbortController();
  const { signal } = end;
  document.addEventListener("pointermove", move, { signal });
  document.addEventListener("pointerup", (event) => (end.abort(), done(event)), { signal });
  document.addEventListener("pointercancel", () => (end.abort(), edit({ action: "" })), { signal });
}

// Steps from the list.
document.addEventListener("dragstart", (event) => {
  event.dataTransfer?.setData("text/plain", event.target.dataset?.step ?? "");
});
work.addEventListener("dragover", (event) => event.target.closest("#canvas") && event.preventDefault());
work.addEventListener("drop", (event) => {
  const name = event.dataTransfer.getData("text/plain");
  if (!event.target.closest("#canvas") || !name) return;
  event.preventDefault();
  const canvas = $("#canvas").getBoundingClientRect();
  const { x, y } = $("#sheet")
    ? onSheet(event)
    : { x: event.clientX - canvas.left, y: event.clientY - canvas.top };
  edit({ action: "add", step: name, right: x, down: y });
});
$("#search").addEventListener("input", (event) => {
  const wanted = event.target.value.toLowerCase().replaceAll(" ", "_");
  for (const group of document.querySelectorAll("#steps details")) {
    let found = false;
    for (const button of group.querySelectorAll("button")) {
      const fits = (button.dataset.step + button.title).toLowerCase().includes(wanted)
        || button.title.toLowerCase().includes(event.target.value.toLowerCase());
      button.hidden = !fits;
      found ||= fits;
    }
    group.hidden = !found;
    if (wanted) group.open = true;
  }
});

addEventListener("beforeunload", (event) => {
  if (text() !== saved || $("#text").value !== $("#text").defaultValue) event.preventDefault();
});

async function showJobs() {
  try {
    const answer = document.hidden ? null : await ask("/jobs");
    // Not while a button in it is held, or the click would be lost.
    if (answer?.ok && !$("#jobs:active")) $("#jobs").innerHTML = await answer.text();
  } catch {
    $("#jobs").textContent = "The server does not answer.";
  }
  setTimeout(showJobs, 1000);
}
showJobs();
check();
