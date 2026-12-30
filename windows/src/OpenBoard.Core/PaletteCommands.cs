namespace OpenBoard.Core;

public sealed record PaletteCommand(string Id, string Title, string Glyph, string? Shortcut, string Keywords, Action<AppModel> Run)
{
    public bool Matches(IEnumerable<string> words)
    {
        var haystack = Split(Title + " " + Keywords);
        return words.All(word => haystack.Any(part => part.StartsWith(word, StringComparison.Ordinal)));
    }

    private static List<string> Split(string text)
    {
        var parts = new List<string>();
        var current = new System.Text.StringBuilder();
        foreach (var c in text.ToLowerInvariant())
        {
            if (char.IsLetterOrDigit(c)) current.Append(c);
            else if (current.Length > 0)
            {
                parts.Add(current.ToString());
                current.Clear();
            }
        }
        if (current.Length > 0) parts.Add(current.ToString());
        return parts;
    }

    public static string[] Words(string query) =>
        query.ToLowerInvariant().Split(' ', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);

    public static List<PaletteCommand> Matching(AppModel model, string query)
    {
        var words = Words(query);
        return words.Length == 0 ? new List<PaletteCommand>() : Available(model).Where(command => command.Matches(words)).ToList();
    }

    public static List<PaletteCommand> Available(AppModel model)
    {
        PaletteCommand C(string id, string title, string glyph, string? shortcut, string keywords, Action<AppModel> run) =>
            new(id, title, glyph, shortcut, keywords, run);
        var commands = new List<PaletteCommand>
        {
            C("run-connectors", "Run All Connectors", "\uE895", "Ctrl+F5", "run all connectors sync refresh integrations", m => m.RunAllConnectors()),
            C("new-task", L10n.Get("Cmd_NewWorkItem"), "", "Ctrl+N", "new work item create add task issue", m => m.BeginNewTask()),
            C("new-project", L10n.Get("Cmd_NewProject"), "", "Ctrl+Shift+N", "new project create add space", m => m.BeginNewProject()),
            C("home", L10n.Get("Cmd_GoToHome"), "", "Ctrl+0", "go to home", m => m.Destination = Destination.Home),
            C("all-projects", L10n.Get("Cmd_AllProjects"), "", "Ctrl+P", "all projects list switch go", m => m.ShowProjectList()),
            C("manage", L10n.Get("Cmd_ManageProjects"), "", "Ctrl+Alt+P", "manage projects archive restore reorder", m => m.IsManagingProjects = true),
            C("sidebar", L10n.Get(model.IsSidebarVisible ? "Cmd_HideSidebar" : "Cmd_ShowSidebar"), "", "Ctrl+S", "hide show sidebar toggle", m => m.ToggleSidebar()),
            C("frame", L10n.Get(model.ShowsPageFrame ? "Cmd_HidePageFrame" : "Cmd_ShowPageFrame"), "", "Ctrl+Alt+F", "hide show page frame toggle border window",
                m => m.ShowsPageFrame = !m.ShowsPageFrame),
        };

        if (model.SpaceProject is { } project)
        {
            var name = project.Name;
            commands.AddRange(new[]
            {
                C("theme", L10n.Format("Palette_EditThemeOf", name), "", "Ctrl+Shift+T", "edit theme color colour gradient grain " + name, m => m.EditTheme(project)),
                C("icon", L10n.Format("Palette_ChangeIconOf", name), "", "Ctrl+Alt+I", "change icon emoji symbol " + name, m => m.ChangeIcon(project)),
                C("rename-project", L10n.Format("Palette_RenameTarget", name), "", "Ctrl+Alt+R", "rename project " + name, m => m.BeginRename(project)),
                C("settings", L10n.Format("Palette_ProjectSettingsFor", name), "", "Ctrl+Alt+,", "project settings key labels " + name, m => m.ProjectBeingEdited = project),
                C("module", L10n.Format("Palette_NewModuleIn", name), "", "Ctrl+Alt+M", "new module create " + name, m => m.NewModule(project)),
                C("archived-items", L10n.Format("Palette_ArchivedIn", name), "", null, "archived work items restore " + name, m => m.ArchiveProjectId = project.Id),
                C("archive", L10n.Format("Palette_ArchiveTarget", name), "", "Ctrl+Alt+A", "archive project " + name, m => m.ArchiveProject(project)),
            });
            for (var index = 0; index < ProjectTabs.All.Length; index++)
            {
                var tab = ProjectTabs.All[index];
                commands.Add(C($"tab-{tab}", L10n.Format("Cmd_GoToTarget", tab.Title()), tab.Glyph(), $"Ctrl+{index + 1}", $"{name} {tab}", m =>
                {
                    m.Destination = Destination.Project(project.Id);
                    m.ProjectTab = tab;
                }));
            }
            foreach (var layout in new[] { WorkLayout.Kanban, WorkLayout.List })
            {
                commands.Add(C($"layout-{AppSettings.RawValue(layout)}", L10n.Format("Palette_ShowWorkItemsAs", layout.Title()), layout.Glyph(), null,
                    $"board view layout {layout}", m =>
                    {
                        m.Settings.Set(SettingKey.WorkLayout, layout);
                        m.Destination = Destination.Project(project.Id);
                        m.ProjectTab = ProjectTab.WorkItems;
                    }));
            }
        }

        foreach (var other in model.Projects)
        {
            commands.Add(C($"switch-{other.Id}", L10n.Format("Palette_SwitchTo", other.Name), "", null, other.Key + " switch project space",
                m => m.Pager.Show(other.Id, m)));
        }

        if (model.SelectedTask is { } task)
        {
            var id = model.Identifier(task);
            var displayId = L10n.Ltr(id);
            var pinned = model.IsPinned(PinKind.Task, task.Id, task.ProjectId);
            commands.AddRange(new[]
            {
                C("task-rename", L10n.Format("Palette_RenameTarget", displayId), "", "Ctrl+Shift+R", $"rename title task {id}", m => m.RenamingTaskId = task.Id),
                C("task-done", L10n.Format("Palette_MarkTaskDone", displayId), "", "Ctrl+Enter", $"mark done complete finish close {id}", m => m.SetTaskStatus(TaskStatus.Done, task)),
                C("task-pin", L10n.Format(pinned ? "Palette_UnpinTask" : "Palette_PinTask", displayId), "", null, $"pin unpin sidebar task {id}", m =>
                {
                    if (m.IsPinned(PinKind.Task, task.Id, task.ProjectId)) m.Unpin(PinKind.Task, task.Id);
                    else m.PinItem(PinKind.Task, task.Id);
                }),
                C("task-archive", L10n.Format("Palette_ArchiveTarget", displayId), "", null, $"archive hide remove task {id}", m => m.ArchiveTask(task)),
                C("task-delete", L10n.Format("Palette_DeleteTarget", displayId), "", null, $"delete remove task {id}", m => m.RequestDelete(task)),
            });
            if (task.AgentSession.Holds())
                commands.Add(C("task-release", L10n.Format("Palette_ReleaseTaskFrom", displayId, task.Agent), "\uE945", "Ctrl+Alt+L", $"release agent claim unclaim {id} {task.Agent}",
                    m => m.ReleaseTask(task)));
            foreach (var lane in model.LanesFor(task.ProjectId).Where(lane => lane.Id != task.LaneId))
            {
                commands.Add(C($"task-lane-{lane.Id}", L10n.Format("Palette_MoveTaskTo", displayId, lane.Name), lane.Status.Glyph(), null, $"move status lane {id} {lane.Name}",
                    m => m.MoveTask(task.Id, lane, 0)));
            }
            foreach (var priority in Names.Priorities.Where(priority => priority != task.Priority))
            {
                commands.Add(C($"task-priority-{priority}", L10n.Format("Palette_SetPriority", displayId, priority.Title()), "", null,
                    $"priority urgent important {id} {priority}", m => m.SetPriority(priority, task)));
            }
        }
        return commands;
    }
}
