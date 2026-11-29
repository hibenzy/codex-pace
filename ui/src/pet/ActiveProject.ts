export type CodexTaskActivity = {
  status: string;
  title: string;
  sessionName: string;
  latestPrompt: string;
  latestResponse: string;
  projectName: string | null;
  updatedAt: number;
};

export type ActiveProject = {
  projectName: string;
  sessions: CodexTaskActivity[];
};

export function activeProjectsForTasks(tasks: readonly CodexTaskActivity[]): ActiveProject[] {
  const groups = new Map<string, CodexTaskActivity[]>();
  for (const task of tasks
    .filter((task) => task.status === "running" || task.status === "needsInput")
    .slice()
    .sort((left, right) => right.updatedAt - left.updatedAt)) {
    const projectName = task.projectName?.trim() || "";
    groups.set(projectName, [...(groups.get(projectName) ?? []), task]);
  }
  return [...groups].map(([projectName, sessions]) => ({
    projectName,
    sessions,
  }));
}
