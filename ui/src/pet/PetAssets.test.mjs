import assert from "node:assert/strict";
import test from "node:test";
import { petAnimationClipId, taskActivitiesForDisplay, taskActivityAt, taskAnimationClipId } from "./TaskAnimation.ts";
import { quotaProgressReadout, quotaWindowLabel } from "./QuotaReadouts.ts";
import {
  PET_SPRITE_CELL_HEIGHT,
  PET_SPRITE_CELL_WIDTH,
  PET_WINDOW_WIDTH,
  petWindowHeight,
} from "./PetWindowLayout.ts";
import { activeProjectsForTasks } from "./ActiveProject.ts";

test("quota readout labels use actual window duration in both languages", () => {
  assert.equal(quotaWindowLabel(300, "zh-CN"), "5 小时");
  assert.equal(quotaWindowLabel(10_080, "zh-CN"), "1 周");
  assert.equal(quotaWindowLabel(300, "en"), "5h");
  assert.equal(quotaWindowLabel(10_080, "en"), "1 week");
  assert.equal(quotaWindowLabel(720, "zh-CN"), "12 小时");
  assert.equal(quotaWindowLabel(null, "en"), "Quota window");
});

test("quota readout shows usage and elapsed-time percentages without substituting zero for missing time", () => {
  assert.equal(quotaProgressReadout(300, 14, 0.253, "zh-CN"), "5 小时 · 用量 14% · 时间 25%");
  assert.equal(quotaProgressReadout(10_080, 15, 0.144, "en"), "1 week · Usage 15% · Time 14%");
  assert.equal(quotaProgressReadout(300, 0, null, "zh-CN"), "5 小时 · 用量 0% · 时间 暂不可用");
});

test("pet window expands to the full content height without a screen-height cap", () => {
  assert.equal(petWindowHeight(160), 180);
  assert.equal(petWindowHeight(220), 220);
  assert.equal(petWindowHeight(430), 430);
  assert.equal(petWindowHeight(900), 900);
});

test("pet window is compact while preserving the original cat sprite size", () => {
  assert.equal(PET_WINDOW_WIDTH, 260);
  assert.equal(PET_SPRITE_CELL_WIDTH, 108);
  assert.equal(PET_SPRITE_CELL_HEIGHT, 117);
});

test("all active sessions are shown, grouped by project and ordered by recent activity", () => {
  const alpha = { status: "running", title: "Alpha task", projectName: "Alpha", updatedAt: 10 };
  const alphaWaiting = { status: "needsInput", title: "Alpha approval", projectName: "Alpha", updatedAt: 9 };
  const beta = { status: "running", title: "Beta task", projectName: "Beta", updatedAt: 11 };
  const betaReady = { status: "ready", title: "Finished Beta task", projectName: "Beta", updatedAt: 12 };
  assert.deepEqual(activeProjectsForTasks([alpha, alphaWaiting, beta, betaReady]), [
    { projectName: "Beta", sessions: [beta] },
    { projectName: "Alpha", sessions: [alpha, alphaWaiting] },
  ]);
});

test("active sessions without a project remain visible in an unnamed project group", () => {
  assert.deepEqual(activeProjectsForTasks([
    { status: "ready", title: "Finished", projectName: "Alpha", updatedAt: 10 },
    { status: "running", title: "Known project", projectName: "Alpha", updatedAt: 10 },
    { status: "needsInput", title: "Unknown current project", projectName: null, updatedAt: 11 },
  ]), [
    { projectName: "", sessions: [{ status: "needsInput", title: "Unknown current project", projectName: null, updatedAt: 11 }] },
    { projectName: "Alpha", sessions: [{ status: "running", title: "Known project", projectName: "Alpha", updatedAt: 10 }] },
  ]);
});

test("task activity selection rotates safely across concurrent tasks", () => {
  const tasks = [{ title: "first" }, { title: "second" }];
  assert.equal(taskActivityAt(tasks, 0).title, "first");
  assert.equal(taskActivityAt(tasks, 1).title, "second");
  assert.equal(taskActivityAt(tasks, 2).title, "first");
  assert.equal(taskActivityAt([], 0), null);
});

test("blank session records do not interrupt titled task rotation", () => {
  const titled = { title: "正在处理的任务", status: "running" };
  assert.deepEqual(taskActivitiesForDisplay([titled, { title: "", status: "ready" }]), [titled]);
  assert.deepEqual(taskActivitiesForDisplay([{ title: "", status: "ready" }]), [
    { title: "", status: "ready" },
  ]);
});

test("task activity rotates through matching pet animations", () => {
  assert.equal(taskAnimationClipId("running"), "work");
  assert.equal(taskAnimationClipId("running", 1), "running-right");
  assert.equal(taskAnimationClipId("running", 2), "running-left");
  assert.equal(taskAnimationClipId("running", 3), "jumping");
  assert.equal(taskAnimationClipId("running", 4), "work");
  assert.equal(taskAnimationClipId("needsInput"), "review");
  assert.equal(taskAnimationClipId("ready"), "idle");
  assert.equal(taskAnimationClipId("interrupted"), "failed");
  assert.equal(taskAnimationClipId("unknown"), null);
});

test("pet state keeps cycling within its visual state and reset remains a one-shot", () => {
  assert.equal(petAnimationClipId(null, "CALM", 0), "idle");
  assert.equal(petAnimationClipId(null, "CALM", 1), "running-left");
  assert.equal(petAnimationClipId("running", "RESET_CELEBRATION", 1), "waving");
  assert.equal(petAnimationClipId(null, "RESTING", 7), "idle");
});
