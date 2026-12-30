using System.ComponentModel;
using System.Runtime.CompilerServices;

namespace OpenBoard.Core;


public sealed record Destination(string? ProjectId)
{
    public static readonly Destination Home = new((string?)null);
    public static Destination Project(string id) => new(id);
    public bool IsHome => ProjectId is null;
}

public enum ProjectTab { Overview, WorkItems, Modules, Labels }

public static class ProjectTabs
{
    public static readonly ProjectTab[] All = { ProjectTab.Overview, ProjectTab.WorkItems, ProjectTab.Modules, ProjectTab.Labels };

    public static string Title(this ProjectTab tab) => tab switch
    {
        ProjectTab.Overview => L10n.Get("Tab_Overview"),
        ProjectTab.WorkItems => L10n.Get("Tab_Board"),
        ProjectTab.Modules => L10n.Get("Tab_Modules"),
        _ => L10n.Get("Tab_Labels"),
    };

    public static string Glyph(this ProjectTab tab) => tab switch
    {
        ProjectTab.Overview => "",
        ProjectTab.WorkItems => "",
        ProjectTab.Modules => "",
        _ => "",
    };
}

public sealed record TaskDraft
{
    public Guid Id { get; init; } = Guid.NewGuid();
    public string ProjectId { get; set; } = "";
    public string LaneId { get; set; } = "";
    public string Title { get; set; } = "";
    public string Notes { get; set; } = "";
    public TaskKind Kind { get; set; } = TaskKind.Task;
    public Priority Priority { get; set; } = Priority.None;
    public HashSet<string> LabelIds { get; set; } = new();
    public string? DueDate { get; set; }
    public string? ModuleId { get; set; }
    public string? EditingTaskId { get; set; }
    /// The work item as it was when the sheet opened, so saving changes only what the sheet changed.
    public TaskItem? Base { get; init; }

    public static TaskDraft Editing(TaskItem task) => new()
    {
        ProjectId = task.ProjectId, LaneId = task.LaneId, Title = task.Title, Notes = task.Notes, Kind = task.Kind,
        Priority = task.Priority, LabelIds = task.LabelIds.ToHashSet(), DueDate = task.DueDate, ModuleId = task.ModuleId,
        EditingTaskId = task.Id, Base = task,
    };
}

public sealed record PinnedItem(Pin Pin, TaskItem? Task, Module? Module);

public enum Presentation
{
    Search, NewTask, ThemeEditor, IconEditor, ManageProjects, Archive, ProjectSettings,
    ProjectDeletion, LaneRename, LaneDeletion, ModuleDeletion, LabelDeletion, TaskDeletion, AddLink, ModuleEditor, NewModule, ProjectList,
}

public interface IPager
{
    void Show(string id, AppModel model);
    void FinishPending(AppModel model);
    void Hold(string? id);
    string? CurrentId(AppModel model);
}

public sealed class InstantPager : IPager
{
    private string? anchor;
    public void Show(string id, AppModel model)
    {
        anchor = null;
        model.LandPager(id);
    }
    public void FinishPending(AppModel model) { }
    public void Hold(string? id) => anchor = id;
    public string? CurrentId(AppModel model) => anchor ?? (model.ProjectDraft is not null ? AppModel.DraftId : model.SpaceId);
}

public sealed class AppModel : INotifyPropertyChanged
{
    public const string DraftId = "new-project";

    public ProjectStore Store { get; }
    public string StorePath { get; }
    public AppSettings Settings { get; }
    public IPager Pager { get; set; } = new InstantPager();

    public event PropertyChangedEventHandler? PropertyChanged;
    public event Action? Reloaded;

    public IReadOnlyList<Project> Projects { get; private set; } = Array.Empty<Project>();
    public IReadOnlyList<Lane> Lanes { get; private set; } = Array.Empty<Lane>();
    public IReadOnlyList<TaskLabel> Labels { get; private set; } = Array.Empty<TaskLabel>();
    public IReadOnlyList<Module> Modules { get; private set; } = Array.Empty<Module>();
    public IReadOnlyList<TaskItem> Tasks { get; private set; } = Array.Empty<TaskItem>();
    private Dictionary<string, List<TaskItem>> tasksByLane = new();
    private Dictionary<string, List<TaskItem>> tasksByProject = new();
    private Dictionary<string, Project> projectsById = new(StringComparer.Ordinal);
    private Dictionary<string, TaskLabel> labelsById = new(StringComparer.Ordinal);
    private Dictionary<string, Module> modulesById = new(StringComparer.Ordinal);
    private Dictionary<string, IReadOnlyList<TaskLabel>> cachedLabelsByProject = new(StringComparer.Ordinal);
    private Dictionary<string, IReadOnlyList<Module>> cachedModulesByProject = new(StringComparer.Ordinal);
    private Dictionary<string, List<Pin>> pinsByProject = new();
    private HashSet<string> blockedTaskIds = new();
    private string? lastSpaceId;
    private long seenDataVersion;
    private bool isShowingWelcome;
    private bool creatingProjectFromWelcome;
    private string? firstBoardId;
    private bool firstTaskAdded;
    public bool IsFirstBoard => firstBoardId is not null && firstBoardId == Destination.ProjectId;
    public bool ShowFirstTaskAction => IsFirstBoard && !firstTaskAdded && Tasks.Count == 0 && !HasActiveFilters;
    private readonly long defaultProjectGrain;

    public bool IsShowingWelcome
    {
        get => isShowingWelcome;
        private set => Set(ref isShowingWelcome, value);
    }

    public bool IsCreatingProjectFromWelcome => creatingProjectFromWelcome;

    public AppModel(ProjectStore store, string storePath, AppSettings settings,
        Onboarding.LaunchProfile? launchProfile = null, bool supportsDefaultGrain = true)
    {
        Store = store;
        StorePath = storePath;
        Settings = settings;
        defaultProjectGrain = Onboarding.DefaultThemeGrain(supportsDefaultGrain);
        Projects = Attempt(() => store.Projects(false)) ?? new List<Project>();
        IndexProjects();
        var last = settings.String(SettingKey.LastProjectId);
        lastSpaceId = last.Length > 0 ? last : null;
        if (settings.Choice(SettingKey.LaunchPage, LaunchPage.LastProject) == LaunchPage.LastProject
            && lastSpaceId is { } id && projectsById.ContainsKey(id))
        {
            destination = Destination.Project(id);
        }
        ReloadPins();
        BindBoardProject();
        ReloadTasks();
        seenDataVersion = Attempt(() => store.DataVersion());
        if (launchProfile is { } profile && !profile.StoreExistedBeforeOpen && !profile.SettingsExistedBeforeLoad &&
            !profile.IsSeededTest && Projects.Count == 0)
        {
            var allProjects = Attempt(() => store.Projects(true)) ?? new List<Project>();
            isShowingWelcome = Onboarding.ShouldShowWelcome(profile, settings, allProjects);
        }
    }

    private void IndexProjects() =>
        projectsById = Projects.ToDictionary(project => project.Id, StringComparer.Ordinal);

    private void BindBoardProject() => Settings.UseBoardProject(SpaceId);

    private bool Set<T>(ref T field, T value, [CallerMemberName] string name = "")
    {
        if (EqualityComparer<T>.Default.Equals(field, value)) return false;
        field = value;
        PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(name));
        return true;
    }

    private void Changed(string name) => PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(name));


    private Destination destination = Destination.Home;
    public Destination Destination
    {
        get => destination;
        set
        {
            if (!Set(ref destination, value)) return;
            SelectedTaskId = null;
            AddingTaskInLaneId = null;
            ClearFilters();
            if (value.ProjectId is { } id)
            {
                Settings.Set(SettingKey.LastProjectId, id);
                lastSpaceId = id;
            }
            BindBoardProject();
            ReloadTasks();
        }
    }

    private ProjectTab projectTab = ProjectTab.WorkItems;
    public ProjectTab ProjectTab
    {
        get => projectTab;
        set
        {
            if (!Set(ref projectTab, value)) return;
            SelectedTaskId = null;
            AddingTaskInLaneId = null;
        }
    }

    private string? selectedTaskId;
    public string? SelectedTaskId
    {
        get => selectedTaskId;
        set
        {
            if (!Set(ref selectedTaskId, value)) return;
            if (RenamingTaskId is not null && RenamingTaskId != value) RenamingTaskId = null;
            Changed(nameof(SelectedTask));
            Changed(nameof(ShowsInspector));
        }
    }

    private string? renamingTaskId;
    public string? RenamingTaskId { get => renamingTaskId; set => Set(ref renamingTaskId, value); }

    private string? addingTaskInLaneId;
    public string? AddingTaskInLaneId { get => addingTaskInLaneId; set => Set(ref addingTaskInLaneId, value); }

    private bool isDragging;
    public bool IsDragging { get => isDragging; set => Set(ref isDragging, value); }

    private bool isSidebarVisible = true;
    public bool IsSidebarVisible { get => isSidebarVisible; set => Set(ref isSidebarVisible, value); }

    public void ToggleSidebar() => IsSidebarVisible = !IsSidebarVisible;

    public bool ShowsPageFrame
    {
        get => Settings.Bool(SettingKey.PageFrame);
        set
        {
            Settings.Set(SettingKey.PageFrame, value);
            Changed(nameof(ShowsPageFrame));
        }
    }

    public Project? SelectedProject => destination.ProjectId is { } id && projectsById.TryGetValue(id, out var project) ? project : null;

    public string? SpaceId
    {
        get
        {
            if (destination.ProjectId is { } id) return id;
            if (lastSpaceId is { } last && projectsById.ContainsKey(last)) return last;
            return Projects.FirstOrDefault()?.Id;
        }
    }

    public Project? SpaceProject => SpaceId is { } id ? ProjectWithId(id) : null;

    public bool ShowsInspector => !destination.IsHome && projectTab == ProjectTab.WorkItems && SelectedTask is not null;

    public TaskItem? SelectedTask => selectedTaskId is null ? null : Tasks.FirstOrDefault(task => task.Id == selectedTaskId);

    public Lane? BacklogLane => Lanes.FirstOrDefault(lane => lane.Status == TaskStatus.Backlog);

    public List<Lane> BoardLanes => Lanes.Where(lane => lane.Status != TaskStatus.Backlog).ToList();

    public IReadOnlyList<TaskItem> TasksIn(Lane lane) =>
        tasksByLane.TryGetValue(lane.Id, out var tasks) ? tasks : Array.Empty<TaskItem>();

    public List<TaskItem> VisibleTasks(Lane lane, long? doneCutoff = null) =>
        TasksIn(lane).Where(task =>
        {
            if (!MatchesFilters(task)) return false;
            if (lane.Status != TaskStatus.Done || doneCutoff is not { } cutoff || task.CompletedAt is not { } completed) return true;
            return completed >= cutoff;
        }).ToList();

    public Project? ProjectOf(TaskItem task) => projectsById.TryGetValue(task.ProjectId, out var project) ? project : null;

    public Project? ProjectWithId(string id) => id == DraftId ? ProjectDraft : projectsById.TryGetValue(id, out var project) ? project : null;

    public string Identifier(TaskItem task) => $"{ProjectOf(task)?.Key ?? ""}-{task.Number}";

    public IReadOnlyList<Lane> LanesFor(string projectId) =>
        projectId == SelectedProject?.Id ? Lanes : Attempt(() => Store.Lanes(projectId)) ?? new List<Lane>();

    public IReadOnlyList<TaskLabel> LabelsFor(string projectId)
    {
        if (projectId == SelectedProject?.Id) return Labels;
        if (cachedLabelsByProject.TryGetValue(projectId, out var cached)) return cached;
        var loaded = (IReadOnlyList<TaskLabel>)(Attempt(() => Store.Labels(projectId)) ?? new List<TaskLabel>());
        cachedLabelsByProject[projectId] = loaded;
        return loaded;
    }

    public IReadOnlyList<TaskItem> TasksFor(string projectId)
    {
        if (projectId == SelectedProject?.Id) return Tasks;
        if (destination.IsHome) return tasksByProject.TryGetValue(projectId, out var homeTasks) ? homeTasks : Array.Empty<TaskItem>();
        return Attempt(() => Store.Tasks(projectId)) ?? new List<TaskItem>();
    }

    public IReadOnlyList<Module> ModulesFor(string projectId)
    {
        if (projectId == SelectedProject?.Id) return Modules;
        if (cachedModulesByProject.TryGetValue(projectId, out var cached)) return cached;
        var loaded = (IReadOnlyList<Module>)(Attempt(() => Store.Modules(projectId)) ?? new List<Module>());
        cachedModulesByProject[projectId] = loaded;
        return loaded;
    }

    public List<TaskLabel> LabelsOf(TaskItem task)
    {
        if (task.LabelIds.Count == 0) return new List<TaskLabel>(0);
        if (task.ProjectId == SelectedProject?.Id)
        {
            var found = new List<TaskLabel>(task.LabelIds.Count);
            foreach (var id in task.LabelIds)
            {
                if (labelsById.TryGetValue(id, out var label)) found.Add(label);
            }
            return found;
        }
        var available = LabelsFor(task.ProjectId);
        return task.LabelIds.Select(id => available.FirstOrDefault(label => label.Id == id)).OfType<TaskLabel>().ToList();
    }

    public Module? ModuleOf(TaskItem task)
    {
        if (task.ModuleId is not { } id) return null;
        if (task.ProjectId == SelectedProject?.Id) return modulesById.TryGetValue(id, out var module) ? module : null;
        return ModulesFor(task.ProjectId).FirstOrDefault(module => module.Id == id);
    }

    public List<TaskItem> TasksWithLabel(TaskLabel label) => Tasks.Where(task => task.LabelIds.Contains(label.Id)).ToList();

    public List<TaskItem> TasksInModule(Module module) => Tasks.Where(task => task.ModuleId == module.Id).ToList();

    public TaskItem? ParentOf(TaskItem task) =>
        task.ParentId is not { } id ? null
            : TasksFor(task.ProjectId).FirstOrDefault(other => other.Id == id) ?? ArchivedTasks(task.ProjectId).FirstOrDefault(other => other.Id == id);

    public List<TaskItem> SubtasksOf(TaskItem task) =>
        TasksFor(task.ProjectId).Where(other => other.ParentId == task.Id).ToList();

    private Dictionary<string, (int Done, int Total)> subtaskProgress = new();
    private IReadOnlyList<TaskItem>? subtaskProgressOf;

    /// How many subtasks of a loaded task are done; the board asks for every card, so it's counted once per list.
    public (int Done, int Total) SubtaskProgress(TaskItem task)
    {
        if (!ReferenceEquals(subtaskProgressOf, Tasks))
        {
            subtaskProgress = Tasks.Where(item => item.ParentId is not null).GroupBy(item => item.ParentId!)
                .ToDictionary(group => group.Key, group => (group.Count(item => item.Status == TaskStatus.Done), group.Count()));
            subtaskProgressOf = Tasks;
        }
        return subtaskProgress.GetValueOrDefault(task.Id);
    }

    public bool AddSubtask(TaskItem parent, string title)
    {
        var trimmed = title.Trim();
        if (trimmed.Length == 0) return false;
        var lanes = LanesFor(parent.ProjectId);
        var lane = lanes.FirstOrDefault(l => l.Status == TaskStatus.Todo) ?? lanes.FirstOrDefault();
        if (lane is null) return false;
        if (Attempt(() => Store.CreateTask(lane.Id, trimmed, false, parent.Id)) is null) return false;
        ReloadTasks();
        return true;
    }

    public List<TaskChange> History(TaskItem task)
    {
        try { return Store.TaskHistory(task.Id); }
        catch (CoreException) { return new List<TaskChange>(); }
    }

    /// Sets back what a History entry set, as a new edit every device takes.
    public void RestoreChange(TaskChange change)
    {
        if (!change.CanRestore) return;
        Attempt(() => Store.RestoreChange($"t{change.Seq}"));
        Reload();
    }

    public bool IsBlocked(string taskId) => blockedTaskIds.Contains(taskId);

    public void RunAllConnectors()
    {
        try
        {
            var errors = new List<string>();
            foreach (var info in Store.Hub("list").EnumerateArray())
            {
                if (!info.GetProperty("enabled").GetBoolean() || info.GetProperty("running").GetBoolean()
                    || info.GetProperty("question").ValueKind != System.Text.Json.JsonValueKind.Null) continue;
                var id = info.GetProperty("id").GetString();
                try { Store.Hub("run", new System.Text.Json.Nodes.JsonObject { ["id"] = id }); }
                catch (CoreException error) { errors.Add($"{id} · {error.UserMessage}"); }
            }
            if (errors.Count > 0) ErrorMessage = string.Join(Environment.NewLine, errors);
        }
        catch (CoreException error) { ErrorMessage = error.UserMessage; }
    }

    public List<ItemLink> LinksFor(string taskId)
    {
        try { return Store.ItemLinks(taskId); }
        catch (CoreException) { return new List<ItemLink>(); }
    }

    public List<OutsideLink> OutsideLinksFor(string taskId)
    {
        try { return Store.OutsideLinks(taskId); }
        catch (CoreException) { return new List<OutsideLink>(); }
    }

    public TaskItem? FindTaskById(string taskId)
    {
        if (Tasks.FirstOrDefault(task => task.Id == taskId) is { } current) return current;
        foreach (var project in Projects)
        {
            var found = (Attempt(() => Store.Tasks(project.Id)) ?? new List<TaskItem>())
                .Concat(Attempt(() => Store.ArchivedTasks(project.Id)) ?? new List<TaskItem>())
                .FirstOrDefault(task => task.Id == taskId);
            if (found is not null) return found;
        }
        return null;
    }

    public bool CreateItemLink(string sourceItemId, LinkKind kind, string? targetItemId, string? targetRef)
    {
        if (Attempt(() => Store.CreateItemLink(sourceItemId, kind, targetItemId, targetRef)) is null) return false;
        ReloadTasks();
        return true;
    }

    public void DeleteItemLink(string linkId)
    {
        if (!Attempt(() => Store.DeleteItemLink(linkId))) return;
        ReloadTasks();
    }

    public List<Attachment> AttachmentsFor(string taskId)
    {
        try { return Store.Attachments(taskId); }
        catch (CoreException) { return new List<Attachment>(); }
    }

    public Attachment? AddAttachment(string taskId, string sourcePath, string? filename = null)
    {
        var added = Attempt(() => Store.AddAttachment(taskId, sourcePath, filename));
        if (added is not null) Reloaded?.Invoke();
        return added;
    }

    public int AddAttachments(string taskId, IEnumerable<(string SourcePath, string? Filename)> files)
    {
        var added = 0;
        var errors = new List<string>();
        foreach (var (sourcePath, filename) in files)
        {
            try
            {
                Store.AddAttachment(taskId, sourcePath, filename);
                added++;
            }
            catch (CoreException error)
            {
                var label = string.IsNullOrWhiteSpace(filename) ? Path.GetFileName(sourcePath) : filename;
                errors.Add($"{label}: {error.UserMessage}");
            }
        }
        if (added > 0) Reloaded?.Invoke();
        if (errors.Count > 0) ErrorMessage = string.Join("\n", errors);
        return added;
    }

    public bool RemoveAttachment(string id)
    {
        if (!Attempt(() => Store.RemoveAttachment(id))) return false;
        Reloaded?.Invoke();
        return true;
    }

    public string? AttachmentPath(string id)
    {
        try { return Store.AttachmentPath(id); }
        catch (CoreException) { return null; }
    }


    public IReadOnlyList<Pin> PinsFor(string projectId) =>
        pinsByProject.TryGetValue(projectId, out var pins) ? pins : Array.Empty<Pin>();

    public void PinItem(PinKind kind, string itemId)
    {
        Attempt(() => Store.PinItem(kind, itemId));
        ReloadPins();
    }

    public void Unpin(PinKind kind, string itemId)
    {
        Attempt(() => Store.UnpinItem(kind, itemId));
        ReloadPins();
    }

    public void MovePin(string pinId, int index)
    {
        Attempt(() => Store.MovePin(pinId, Math.Max(0, index)));
        ReloadPins();
    }

    public bool IsPinned(PinKind kind, string itemId, string projectId) =>
        PinsFor(projectId).Any(pin => pin.Kind == kind && pin.ItemId == itemId);

    public List<PinnedItem> PinnedItems(string projectId)
    {
        var pins = PinsFor(projectId);
        if (pins.Count == 0) return new List<PinnedItem>();
        var tasks = pins.Any(pin => pin.Kind == PinKind.Task) ? TasksFor(projectId) : Array.Empty<TaskItem>();
        var modules = ModulesFor(projectId);
        var items = new List<PinnedItem>();
        foreach (var pin in pins)
        {
            if (pin.Kind == PinKind.Task && tasks.FirstOrDefault(task => task.Id == pin.ItemId) is { } task) items.Add(new PinnedItem(pin, task, null));
            if (pin.Kind == PinKind.Module && modules.FirstOrDefault(module => !module.Archived && module.Id == pin.ItemId) is { } module) items.Add(new PinnedItem(pin, null, module));
        }
        return items;
    }

    public void ReloadPins()
    {
        var loaded = new Dictionary<string, List<Pin>>();
        foreach (var project in Projects)
        {
            List<Pin> pins;
            try { pins = Store.Pins(project.Id); }
            catch (CoreException) { pins = new List<Pin>(); }
            if (pins.Count > 0) loaded[project.Id] = pins;
        }
        pinsByProject = loaded;
        Reloaded?.Invoke();
    }


    public void Reload()
    {
        Projects = Attempt(() => Store.Projects(false)) ?? new List<Project>();
        IndexProjects();
        cachedLabelsByProject.Clear();
        cachedModulesByProject.Clear();
        if (Projects.Count > 0 && IsShowingWelcome)
        {
            creatingProjectFromWelcome = false;
            CompleteOnboarding();
            IsShowingWelcome = false;
        }
        Changed(nameof(Projects));
        ReloadPins();
        if (destination.ProjectId is { } id && !projectsById.ContainsKey(id))
        {
            Destination = Destination.Home;
        }
        BindBoardProject();
        ReloadTasks();
    }

    public void ReloadTasks()
    {
        cachedLabelsByProject.Clear();
        cachedModulesByProject.Clear();
        if (destination.ProjectId is { } id)
        {
            Lanes = Attempt(() => Store.Lanes(id)) ?? new List<Lane>();
            Labels = Attempt(() => Store.Labels(id)) ?? new List<TaskLabel>();
            Modules = Attempt(() => Store.Modules(id)) ?? new List<Module>();
            Tasks = Attempt(() => Store.Tasks(id)) ?? new List<TaskItem>();
            tasksByProject = new();
        }
        else
        {
            Lanes = Array.Empty<Lane>();
            Labels = Array.Empty<TaskLabel>();
            Modules = Array.Empty<Module>();
            var byProject = new Dictionary<string, List<TaskItem>>(Projects.Count, StringComparer.Ordinal);
            var all = new List<TaskItem>();
            foreach (var project in Projects)
            {
                var list = Attempt(() => Store.Tasks(project.Id)) ?? new List<TaskItem>();
                byProject[project.Id] = list;
                all.AddRange(list);
            }
            tasksByProject = byProject;
            Tasks = all;
        }
        labelsById = Labels.ToDictionary(label => label.Id, StringComparer.Ordinal);
        modulesById = Modules.ToDictionary(module => module.Id, StringComparer.Ordinal);
        LabelFilter = LabelFilter.Where(labelId => labelsById.ContainsKey(labelId)).ToHashSet();
        if (ModuleFilter is { } module && !modulesById.ContainsKey(module)) ModuleFilter = null;
        if (IsFirstBoard && Tasks.Count > 0) firstTaskAdded = true;
        tasksByLane = Tasks.GroupBy(task => task.LaneId).ToDictionary(group => group.Key, group => group.ToList());
        blockedTaskIds = (Attempt(() => Store.BlockedTaskIds(destination.ProjectId)) ?? new List<string>()).ToHashSet();
        if (selectedTaskId is { } selected && Tasks.All(task => task.Id != selected)) SelectedTaskId = null;
        Changed(nameof(Tasks));
        Changed(nameof(SelectedTask));
        Changed(nameof(ShowsInspector));
        Reloaded?.Invoke();
    }

    public bool PollOutsideChanges()
    {
        long version;
        try { version = Store.DataVersion(); }
        catch (CoreException) { return false; }
        if (version == seenDataVersion) return false;
        if (IsDragging || RenamingTaskId is not null || ProjectDraft is not null) return false;
        seenDataVersion = version;
        Reload();
        return true;
    }

    public void Open(TaskItem task)
    {
        Destination = Destination.Project(task.ProjectId);
        ProjectTab = ProjectTab.WorkItems;
        ClearFilters();
        SelectedTaskId = task.Id;
    }


    private HashSet<Priority> priorityFilter = new();
    public HashSet<Priority> PriorityFilter { get => priorityFilter; set { priorityFilter = value; FiltersChanged(); } }
    private HashSet<string> labelFilter = new();
    public HashSet<string> LabelFilter { get => labelFilter; set { labelFilter = value; FiltersChanged(); } }
    private HashSet<TaskKind> kindFilter = new();
    public HashSet<TaskKind> KindFilter { get => kindFilter; set { kindFilter = value; FiltersChanged(); } }
    private string? moduleFilter;
    public string? ModuleFilter { get => moduleFilter; set { moduleFilter = value; FiltersChanged(); } }

    private void FiltersChanged()
    {
        Changed(nameof(HasActiveFilters));
        Changed("Filters");
    }

    public bool HasActiveFilters => PriorityFilter.Count > 0 || LabelFilter.Count > 0 || KindFilter.Count > 0 || ModuleFilter is not null;

    public void ClearFilters()
    {
        priorityFilter = new();
        labelFilter = new();
        kindFilter = new();
        moduleFilter = null;
        FiltersChanged();
    }

    public bool MatchesFilters(TaskItem task)
    {
        if (PriorityFilter.Count > 0 && !PriorityFilter.Contains(task.Priority)) return false;
        if (LabelFilter.Count > 0 && !task.LabelIds.Any(LabelFilter.Contains)) return false;
        if (KindFilter.Count > 0 && !KindFilter.Contains(task.Kind)) return false;
        if (ModuleFilter is { } module && task.ModuleId != module) return false;
        return true;
    }

    public void ShowWorkItems(Module? module = null, TaskLabel? label = null)
    {
        ClearFilters();
        ModuleFilter = module?.Id;
        if (label is not null) LabelFilter = new HashSet<string> { label.Id };
        ProjectTab = ProjectTab.WorkItems;
    }


    public IEnumerable<TaskLabel> SearchLabels(string query)
    {
        var words = PaletteCommand.Words(query);
        if (words.Length == 0) return Array.Empty<TaskLabel>();
        return Projects.SelectMany(project => LabelsFor(project.Id).Where(label =>
            words.Any(word => label.Name.Contains(word, StringComparison.OrdinalIgnoreCase)) &&
            words.All(word => label.Name.Contains(word, StringComparison.OrdinalIgnoreCase) ||
                project.Name.Contains(word, StringComparison.OrdinalIgnoreCase) ||
                project.Key.Contains(word, StringComparison.OrdinalIgnoreCase))))
            .OrderByDescending(label => label.Name.Equals(query.Trim(), StringComparison.OrdinalIgnoreCase))
            .Take(10);
    }

    public SearchResults SearchAll(string query) => Attempt(() => Store.Search(query, 40)) ?? new SearchResults();


    private void ReplaceLocally(TaskItem task, int index)
    {
        var list = Tasks.ToList();
        list[index] = task;
        Tasks = list;
        tasksByLane = Tasks.GroupBy(item => item.LaneId).ToDictionary(group => group.Key, group => group.ToList());
        Changed(nameof(Tasks));
        Changed(nameof(SelectedTask));
        Reloaded?.Invoke();
    }

    private void InsertLocally(TaskItem task, bool atTop)
    {
        var byLane = tasksByLane.ToDictionary(pair => pair.Key, pair => pair.Value.ToList());
        if (!byLane.TryGetValue(task.LaneId, out var laneList))
        {
            laneList = new List<TaskItem>();
            byLane[task.LaneId] = laneList;
        }
        if (atTop) laneList.Insert(0, task);
        else laneList.Add(task);
        ApplyLocalLanes(byLane);
    }

    private bool MoveLocally(TaskItem moved, int index, bool refreshBlocked)
    {
        var byLane = tasksByLane.ToDictionary(pair => pair.Key, pair => pair.Value.ToList());
        var found = false;
        foreach (var laneList in byLane.Values)
        {
            var removed = laneList.RemoveAll(item => item.Id == moved.Id);
            if (removed > 0) found = true;
        }
        if (!found) return false;
        if (!byLane.TryGetValue(moved.LaneId, out var target))
        {
            target = new List<TaskItem>();
            byLane[moved.LaneId] = target;
        }
        target.Insert(Math.Clamp(index, 0, target.Count), moved);
        if (refreshBlocked)
        {
            blockedTaskIds = (Attempt(() => Store.BlockedTaskIds(destination.ProjectId)) ?? new List<string>()).ToHashSet();
        }
        ApplyLocalLanes(byLane);
        return true;
    }

    private void ApplyLocalLanes(Dictionary<string, List<TaskItem>> byLane)
    {
        var flattened = new List<TaskItem>(Tasks.Count + 1);
        var seen = new HashSet<string>(StringComparer.Ordinal);
        foreach (var lane in Lanes)
        {
            if (byLane.TryGetValue(lane.Id, out var laneList))
            {
                flattened.AddRange(laneList);
                seen.Add(lane.Id);
            }
        }
        foreach (var (laneId, laneList) in byLane)
        {
            if (!seen.Contains(laneId)) flattened.AddRange(laneList);
        }
        Tasks = flattened;
        tasksByLane = byLane;
        Changed(nameof(Tasks));
        Changed(nameof(SelectedTask));
        Reloaded?.Invoke();
    }


    private bool isSearching;
    public bool IsSearching
    {
        get => isSearching;
        set
        {
            if (!Set(ref isSearching, value)) return;
            if (value) Opened(Presentation.Search); else SearchQuery = "";
        }
    }

    private string searchQuery = "";
    public string SearchQuery { get => searchQuery; set => Set(ref searchQuery, value); }

    private TaskDraft? taskDraft;
    public TaskDraft? TaskDraft
    {
        get => taskDraft;
        set { if (Set(ref taskDraft, value) && value is not null) Opened(Presentation.NewTask); }
    }

    private Project? projectDraft;
    public Project? ProjectDraft { get => projectDraft; set => Set(ref projectDraft, value); }

    public bool DraftKeyEdited { get; set; }

    private string? themeEditorProjectId;
    public string? ThemeEditorProjectId
    {
        get => themeEditorProjectId;
        set { if (Set(ref themeEditorProjectId, value) && value is not null) Opened(Presentation.ThemeEditor); }
    }

    private string? renamingProjectId;
    public string? RenamingProjectId { get => renamingProjectId; set => Set(ref renamingProjectId, value); }

    private string? iconEditorProjectId;
    public string? IconEditorProjectId
    {
        get => iconEditorProjectId;
        set { if (Set(ref iconEditorProjectId, value) && value is not null) Opened(Presentation.IconEditor); }
    }

    private bool isManagingProjects;
    public bool IsManagingProjects
    {
        get => isManagingProjects;
        set { if (Set(ref isManagingProjects, value) && value) Opened(Presentation.ManageProjects); }
    }

    private bool isShowingProjectList;
    public bool IsShowingProjectList
    {
        get => isShowingProjectList;
        set { if (Set(ref isShowingProjectList, value) && value) Opened(Presentation.ProjectList); }
    }

    private string? archiveProjectId;
    public string? ArchiveProjectId
    {
        get => archiveProjectId;
        set { if (Set(ref archiveProjectId, value) && value is not null) Opened(Presentation.Archive); }
    }

    private Project? projectBeingEdited;
    public Project? ProjectBeingEdited
    {
        get => projectBeingEdited;
        set { if (Set(ref projectBeingEdited, value) && value is not null) Opened(Presentation.ProjectSettings); }
    }

    private Project? projectPendingDeletion;
    public Project? ProjectPendingDeletion
    {
        get => projectPendingDeletion;
        set { if (Set(ref projectPendingDeletion, value) && value is not null) Opened(Presentation.ProjectDeletion); }
    }

    private Lane? laneBeingRenamed;
    public Lane? LaneBeingRenamed
    {
        get => laneBeingRenamed;
        set { if (Set(ref laneBeingRenamed, value) && value is not null) Opened(Presentation.LaneRename); }
    }

    private Lane? lanePendingDeletion;
    public Lane? LanePendingDeletion
    {
        get => lanePendingDeletion;
        set { if (Set(ref lanePendingDeletion, value) && value is not null) Opened(Presentation.LaneDeletion); }
    }
    private Module? modulePendingDeletion;
    public Module? ModulePendingDeletion
    {
        get => modulePendingDeletion;
        set { if (Set(ref modulePendingDeletion, value) && value is not null) Opened(Presentation.ModuleDeletion); }
    }

    private TaskLabel? labelPendingDeletion;
    public TaskLabel? LabelPendingDeletion
    {
        get => labelPendingDeletion;
        set { if (Set(ref labelPendingDeletion, value) && value is not null) Opened(Presentation.LabelDeletion); }
    }

    private TaskItem? taskPendingDeletion;
    public TaskItem? TaskPendingDeletion
    {
        get => taskPendingDeletion;
        set { if (Set(ref taskPendingDeletion, value) && value is not null) Opened(Presentation.TaskDeletion); }
    }

    private TaskItem? taskAddingLink;
    public TaskItem? TaskAddingLink
    {
        get => taskAddingLink;
        set { if (Set(ref taskAddingLink, value) && value is not null) Opened(Presentation.AddLink); }
    }

    private Module? moduleBeingEdited;
    public Module? ModuleBeingEdited
    {
        get => moduleBeingEdited;
        set { if (Set(ref moduleBeingEdited, value) && value is not null) Opened(Presentation.ModuleEditor); }
    }

    private bool isCreatingModule;
    public bool IsCreatingModule
    {
        get => isCreatingModule;
        set { if (Set(ref isCreatingModule, value) && value) Opened(Presentation.NewModule); }
    }

    private string? errorMessage;
    public string? ErrorMessage { get => errorMessage; set => Set(ref errorMessage, value); }

    public Presentation? OpenPresentation =>
        IsSearching ? Presentation.Search
        : TaskDraft is not null ? Presentation.NewTask
        : ThemeEditorProjectId is not null ? Presentation.ThemeEditor
        : IconEditorProjectId is not null ? Presentation.IconEditor
        : IsManagingProjects ? Presentation.ManageProjects
        : ArchiveProjectId is not null ? Presentation.Archive
        : ProjectBeingEdited is not null ? Presentation.ProjectSettings
        : ProjectPendingDeletion is not null ? Presentation.ProjectDeletion
        : LaneBeingRenamed is not null ? Presentation.LaneRename
        : LanePendingDeletion is not null ? Presentation.LaneDeletion
        : ModulePendingDeletion is not null ? Presentation.ModuleDeletion
        : LabelPendingDeletion is not null ? Presentation.LabelDeletion
        : TaskPendingDeletion is not null ? Presentation.TaskDeletion
        : TaskAddingLink is not null ? Presentation.AddLink
        : ModuleBeingEdited is not null ? Presentation.ModuleEditor
        : IsCreatingModule ? Presentation.NewModule
        : IsShowingProjectList ? Presentation.ProjectList
        : null;

    private bool isClosingPresentations;

    private void Opened(Presentation kept)
    {
        if (isClosingPresentations) return;
        isClosingPresentations = true;
        try
        {
            if (kept != Presentation.Search) IsSearching = false;
            if (kept != Presentation.NewTask) TaskDraft = null;
            if (kept != Presentation.ThemeEditor) ThemeEditorProjectId = null;
            if (kept != Presentation.IconEditor) IconEditorProjectId = null;
            if (kept != Presentation.ManageProjects) IsManagingProjects = false;
            if (kept != Presentation.Archive) ArchiveProjectId = null;
            if (kept != Presentation.ProjectSettings) ProjectBeingEdited = null;
            if (kept != Presentation.ProjectDeletion) ProjectPendingDeletion = null;
            if (kept != Presentation.LaneRename) LaneBeingRenamed = null;
            if (kept != Presentation.LaneDeletion) LanePendingDeletion = null;
            if (kept != Presentation.ModuleDeletion) ModulePendingDeletion = null;
            if (kept != Presentation.LabelDeletion) LabelPendingDeletion = null;
            if (kept != Presentation.TaskDeletion) TaskPendingDeletion = null;
            if (kept != Presentation.AddLink) TaskAddingLink = null;
            if (kept != Presentation.ModuleEditor) ModuleBeingEdited = null;
            if (kept != Presentation.NewModule) IsCreatingModule = false;
            if (kept != Presentation.ProjectList) IsShowingProjectList = false;
        }
        finally
        {
            isClosingPresentations = false;
        }
        Changed(nameof(OpenPresentation));
    }

    public void CloseAll()
    {
        IsSearching = false;
        TaskDraft = null;
        ThemeEditorProjectId = null;
        IconEditorProjectId = null;
        IsManagingProjects = false;
        ArchiveProjectId = null;
        ProjectBeingEdited = null;
        ProjectPendingDeletion = null;
        LaneBeingRenamed = null;
        LanePendingDeletion = null;
        ModulePendingDeletion = null;
        LabelPendingDeletion = null;
        TaskPendingDeletion = null;
        TaskAddingLink = null;
        ModuleBeingEdited = null;
        IsCreatingModule = false;
        IsShowingProjectList = false;
        Changed(nameof(OpenPresentation));
    }

    public T? Attempt<T>(Func<T> operation)
    {
        try
        {
            return operation();
        }
        catch (CoreException error)
        {
            ErrorMessage = error.UserMessage;
            return default;
        }
    }

    public bool Attempt(Action operation)
    {
        try
        {
            operation();
            return true;
        }
        catch (CoreException error)
        {
            ErrorMessage = error.UserMessage;
            return false;
        }
    }


    private void CompleteOnboarding()
    {
        if (Settings.Double(SettingKey.OnboardingVersion) < Onboarding.CurrentVersion)
            Settings.Set(SettingKey.OnboardingVersion, Onboarding.CurrentVersion);
    }

    public void StartProjectFromWelcome()
    {
        creatingProjectFromWelcome = true;
        IsShowingWelcome = false;
        BeginNewProject();
    }

    public void SkipWelcome()
    {
        creatingProjectFromWelcome = false;
        CompleteOnboarding();
        IsShowingWelcome = false;
        Destination = Destination.Home;
    }

    public void BeginNewProject()
    {
        if (IsShowingWelcome)
        {
            creatingProjectFromWelcome = true;
            IsShowingWelcome = false;
        }
        IsSidebarVisible = true;
        if (ProjectDraft is not null)
        {
            Pager.Show(DraftId, this);
            return;
        }
        Pager.FinishPending(this);
        Pager.Hold(Pager.CurrentId(this));
        StartProjectDraft();
        Pager.Show(DraftId, this);
    }

    private void StartProjectDraft()
    {
        ProjectDraft = new Project
        {
            Id = DraftId, Icon = "folder", Color = Palette.Tokens[Projects.Count % Palette.Tokens.Length],
            ThemeMode = ThemeMode.Auto, ThemeIntensity = 50, ThemeGrain = defaultProjectGrain,
        };
        DraftKeyEdited = false;
    }

    public void LandPager(string id)
    {
        if (id == DraftId)
        {
            if (ProjectDraft is null) StartProjectDraft();
            return;
        }
        if (ProjectDraft is not null)
        {
            ProjectDraft = null;
            if (ThemeEditorProjectId == DraftId) ThemeEditorProjectId = null;
        }
        if (destination.ProjectId != id) Destination = Destination.Project(id);
    }

    public void EditDraft(Func<Project, Project> change)
    {
        if (ProjectDraft is { } draft) ProjectDraft = change(draft);
    }

    public string DraftKey
    {
        get
        {
            if (ProjectDraft is not { } draft) return "";
            if (DraftKeyEdited) return draft.Key.Trim().ToUpperInvariant();
            try { return Store.SuggestProjectKey(draft.Name); }
            catch (CoreException) { return ""; }
        }
    }

    public string? DraftKeyError
    {
        get
        {
            if (!DraftKeyEdited || ProjectDraft is not { } draft) return null;
            try
            {
                Store.CheckProjectKey(draft.Key);
                return null;
            }
            catch (CoreException error) { return error.UserMessage; }
        }
    }

    public bool CreateDraftProject()
    {
        if (ProjectDraft is not { } draft) return false;
        var draftProject = new NewProject
        {
            Name = draft.Name, Key = DraftKeyEdited ? draft.Key : "", Icon = draft.Icon, Color = draft.Color,
            ThemeColors = draft.ThemeColors.ToList(), ThemeMode = draft.ThemeMode,
            ThemeIntensity = draft.ThemeIntensity, ThemeGrain = draft.ThemeGrain,
        };
        if (Attempt(() => Store.CreateProjectFrom(draftProject)) is not { } project) return false;
        var fromWelcome = creatingProjectFromWelcome || IsShowingWelcome;
        creatingProjectFromWelcome = false;
        if (fromWelcome)
        {
            firstBoardId = project.Id;
            CompleteOnboarding();
            IsShowingWelcome = false;
        }
        ThemeEditorProjectId = null;
        Pager.FinishPending(this);
        Pager.Hold(null);
        ProjectDraft = null;
        Reload();
        Destination = Destination.Project(project.Id);
        ProjectTab = fromWelcome ? ProjectTab.WorkItems : ProjectTab.Overview;
        return true;
    }

    public void CancelNewProject()
    {
        if (ProjectDraft is null) return;
        ThemeEditorProjectId = null;
        if (creatingProjectFromWelcome)
        {
            creatingProjectFromWelcome = false;
            Pager.FinishPending(this);
            Pager.Hold(null);
            ProjectDraft = null;
            IsShowingWelcome = true;
            return;
        }
        if (SpaceId is { } back) Pager.Show(back, this);
        else ProjectDraft = null;
    }

    public void RenameProject(Project project, string name)
    {
        Attempt(() => Store.RenameProject(project.Id, name));
        RenamingProjectId = null;
        Reload();
    }

    public bool UpdateProject(Project project)
    {
        var saved = Attempt(() => Store.UpdateProject(project)) is not null;
        Reload();
        return saved;
    }

    public void EditTheme(Project project)
    {
        BringForward(project);
        ThemeEditorProjectId = project.Id;
    }

    public void PreviewTheme(Project project)
    {
        if (project.Id == DraftId && ProjectDraft is { } draft)
        {
            var themed = draft with
            {
                ThemeColors = project.ThemeColors.ToList(), ThemeMode = project.ThemeMode,
                ThemeIntensity = project.ThemeIntensity, ThemeGrain = project.ThemeGrain,
            };
            if (!themed.Same(draft)) ProjectDraft = themed;
            return;
        }
        var updated = Projects.ToList();
        var index = updated.FindIndex(item => item.Id == project.Id);
        if (index < 0) return;
        updated[index] = project;
        Projects = updated;
        IndexProjects();
        Changed(nameof(PreviewTheme));
    }

    public void SaveTheme(string projectId)
    {
        if (projectId == DraftId || ProjectWithId(projectId) is not { } project) return;
        UpdateProject(project);
    }

    public void MoveProject(string projectId, int index)
    {
        if (Attempt(() => Store.MoveProject(projectId, Math.Max(0, index))) is not { } moved) return;
        Projects = moved;
        IndexProjects();
        Changed(nameof(Projects));
        Reloaded?.Invoke();
    }

    public List<Project> AllProjects() => Attempt(() => Store.Projects(true)) ?? new List<Project>();

    public void RestoreProject(Project project)
    {
        Attempt(() => Store.SetProjectArchived(project.Id, false));
        Reload();
    }

    public void BringForward(Project project)
    {
        IsSidebarVisible = true;
        if (ProjectDraft is not null || SpaceId != project.Id || destination.ProjectId != project.Id)
        {
            Pager.Show(project.Id, this);
        }
    }

    public void BeginRename(Project project)
    {
        BringForward(project);
        RenamingProjectId = project.Id;
    }

    public void ChangeIcon(Project project)
    {
        BringForward(project);
        IconEditorProjectId = project.Id;
    }

    public void NewModule(Project project)
    {
        BringForward(project);
        Destination = Destination.Project(project.Id);
        IsCreatingModule = true;
    }

    public void ShowProjectList()
    {
        IsSidebarVisible = true;
        IsShowingProjectList = true;
    }

    public string? ExportProjectJson(Project project) => Attempt(() => Store.ExportProjectJson(project.Id));

    public void ArchiveProject(Project project)
    {
        Attempt(() => Store.SetProjectArchived(project.Id, true));
        Reload();
    }

    public void DeleteProject(Project project)
    {
        Attempt(() => Store.DeleteProject(project.Id));
        Reload();
    }


    public void CreateLabel(string name, string color, Project project)
    {
        Attempt(() => Store.CreateLabel(project.Id, name, color));
        ReloadTasks();
    }

    public void UpdateLabel(TaskLabel label)
    {
        Attempt(() => Store.UpdateLabel(label));
        ReloadTasks();
    }

    public void DeleteLabel(TaskLabel label)
    {
        Attempt(() => Store.DeleteLabel(label.Id));
        ReloadTasks();
    }

    public void ToggleLabel(TaskLabel label, TaskItem task)
    {
        var ids = task.LabelIds.ToHashSet();
        if (!ids.Remove(label.Id)) ids.Add(label.Id);
        if (Attempt(() => Store.SetTaskLabels(task.Id, ids)) is not { } updated) return;
        var index = Tasks.ToList().FindIndex(item => item.Id == updated.Id);
        if (index >= 0) ReplaceLocally(updated, index);
        else ReloadTasks();
    }

    public void MoveTaskToLabel(TaskItem task, string? fromLabelId, string? toLabelId) =>
        TryMoveTaskToLabel(task, fromLabelId, toLabelId);

    private bool TryMoveTaskToLabel(TaskItem task, string? fromLabelId, string? toLabelId)
    {
        var ids = task.LabelIds.ToHashSet();
        if (toLabelId is null)
        {
            ids.Clear();
        }
        else
        {
            if (fromLabelId is not null) ids.Remove(fromLabelId);
            ids.Add(toLabelId);
        }
        if (ids.SetEquals(task.LabelIds)) return true;
        if (Attempt(() => Store.SetTaskLabels(task.Id, ids)) is not { } updated) return false;
        var index = Tasks.ToList().FindIndex(item => item.Id == updated.Id);
        if (index >= 0) ReplaceLocally(updated, index);
        else ReloadTasks();
        return true;
    }


    public bool SaveModule(Module module, bool isNew)
    {
        var saved = isNew
            ? Attempt(() => Store.CreateModule(module.ProjectId, module.Name, module.Description)) is not null
            : Attempt(() => Store.UpdateModule(module)) is not null;
        ReloadTasks();
        return saved;
    }

    public void SetModuleArchived(Module module, bool archived)
    {
        if (Attempt(() => Store.SetModuleArchived(module.Id, archived)) is null) return;
        if (archived && ModuleFilter == module.Id) ModuleFilter = null;
        ReloadTasks();
        ReloadPins();
    }

    public void DeleteModule(Module module)
    {
        Attempt(() => Store.DeleteModule(module.Id));
        ReloadTasks();
        ReloadPins();
    }


    public void CreateLane(string name)
    {
        if (SelectedProject is not { } project) return;
        if (Attempt(() => Store.CreateLane(project.Id, name, TaskStatus.Doing)) is null) return;
        ReloadTasks();
    }

    public void RenameLane(Lane lane, string name)
    {
        Attempt(() => Store.RenameLane(lane.Id, name));
        ReloadTasks();
    }

    public void SetLaneStatus(TaskStatus status, Lane lane)
    {
        Attempt(() => Store.SetLaneStatus(lane.Id, status));
        ReloadTasks();
    }

    public bool CanMoveLane(Lane lane, int offset)
    {
        var board = BoardLanes;
        var index = board.FindIndex(item => item.Id == lane.Id);
        return index >= 0 && index + offset >= 0 && index + offset < board.Count;
    }

    public void MoveLane(Lane lane, int offset)
    {
        if (!CanMoveLane(lane, offset)) return;
        var index = BoardLanes.FindIndex(item => item.Id == lane.Id);
        Attempt(() => Store.MoveLane(lane.Id, index + offset));
        ReloadTasks();
    }

    public Lane? LaneReceivingTasks(Lane lane)
    {
        var board = BoardLanes;
        var index = board.FindIndex(item => item.Id == lane.Id);
        if (index < 0) return null;
        if (index > 0) return board[index - 1];
        if (index + 1 < board.Count) return board[index + 1];
        return BacklogLane;
    }

    public void DeleteLane(Lane lane)
    {
        if (LaneReceivingTasks(lane) is not { } target) return;
        Attempt(() => Store.DeleteLane(lane.Id, target.Id));
        ReloadTasks();
    }


    public bool NewTasksGoOnTop => Settings.Choice(SettingKey.NewTaskPosition, NewTaskPosition.Bottom) == NewTaskPosition.Top;

    public void BeginNewTask(Lane? lane = null)
    {
        var projectId = lane?.ProjectId ?? SelectedProject?.Id ?? SpaceProject?.Id ?? Projects.FirstOrDefault()?.Id;
        if (projectId is null)
        {
            BeginNewProject();
            return;
        }
        var projectLanes = LanesFor(projectId);
        var target = (lane is not null ? projectLanes.FirstOrDefault(item => item.Id == lane.Id) : null)
            ?? projectLanes.FirstOrDefault(item => item.Status == TaskStatus.Todo)
            ?? projectLanes.FirstOrDefault();
        if (target is null) return;
        AddingTaskInLaneId = null;
        var draft = new TaskDraft { ProjectId = projectId, LaneId = target.Id };
        if (projectId == SelectedProject?.Id)
        {
            if (ModuleFilter is { } moduleId && Modules.Any(module => module.Id == moduleId))
            {
                draft.ModuleId = moduleId;
            }
            var validLabelIds = Labels.Select(label => label.Id).ToHashSet();
            draft.LabelIds = LabelFilter.Where(validLabelIds.Contains).ToHashSet();
            draft.Kind = NewKind;
            draft.Priority = NewPriority;
        }
        TaskDraft = draft;
    }

    // What a new work item starts with where filters are on, so it doesn't drop out of view: what a new item
    // has anyway when that passes, else the first that does, in the menus' order.
    private TaskKind NewKind =>
        KindFilter.Count == 0 || KindFilter.Contains(TaskKind.Task) ? TaskKind.Task : Names.Kinds.First(KindFilter.Contains);

    private Priority NewPriority =>
        PriorityFilter.Count == 0 || PriorityFilter.Contains(Priority.None) ? Priority.None : PriorityFilter.Max();

    public void BeginTaskFromLane(Lane lane, bool openDetails)
    {
        if (openDetails)
        {
            if (TaskDraft is { EditingTaskId: null } existing && existing.LaneId == lane.Id) return;
            BeginNewTask(lane);
            return;
        }
        AddingTaskInLaneId = lane.Id;
    }

    public bool Create(TaskDraft draft)
    {
        if (Attempt(() => Store.CreateTask(draft.LaneId, draft.Title, NewTasksGoOnTop)) is not { } task) return false;
        var edited = task with
        {
            Notes = draft.Notes, Kind = draft.Kind, Priority = draft.Priority, DueDate = draft.DueDate, ModuleId = draft.ModuleId,
        };
        Attempt(() => Store.UpdateTask(edited));
        if (draft.LabelIds.Count > 0) Attempt(() => Store.SetTaskLabels(task.Id, draft.LabelIds));
        ReloadTasks();
        return true;
    }

    public void OpenInSheet(TaskItem task) => TaskDraft = TaskDraft.Editing(task);

    public bool Apply(TaskDraft draft)
    {
        if (draft.EditingTaskId is not { } id || Tasks.FirstOrDefault(item => item.Id == id) is not { } task) return false;
        var baseTask = draft.Base ?? task;
        var title = draft.Title.Trim();
        if (title.Length == 0) return false;
        Save(baseTask with
        {
            Title = title, Notes = draft.Notes, Kind = draft.Kind, Priority = draft.Priority, DueDate = draft.DueDate,
            ModuleId = draft.ModuleId,
        }, baseTask);
        if (!baseTask.LabelIds.ToHashSet().SetEquals(draft.LabelIds))
        {
            // Only the labels this sheet added or removed; one an agent added meanwhile stays.
            var now = Attempt(() => Store.Tasks(task.ProjectId))?.FirstOrDefault(item => item.Id == id) ?? task;
            var labels = now.LabelIds.Except(baseTask.LabelIds.Except(draft.LabelIds)).Union(draft.LabelIds.Except(baseTask.LabelIds));
            Attempt(() => Store.SetTaskLabels(id, labels));
        }
        if (draft.LaneId != baseTask.LaneId && LanesFor(task.ProjectId).FirstOrDefault(lane => lane.Id == draft.LaneId) is { } target)
        {
            MoveTask(id, target, 0);
        }
        ReloadTasks();
        return true;
    }

    public bool AddTask(string title, Lane lane)
    {
        var atTop = NewTasksGoOnTop;
        if (Attempt(() => Store.CreateTask(lane.Id, title, atTop)) is not { } task) return false;
        if (lane.ProjectId == SelectedProject?.Id)
        {
            var module = Modules.Any(item => item.Id == ModuleFilter) ? ModuleFilter : task.ModuleId;
            var filtered = task with { ModuleId = module, Kind = NewKind, Priority = NewPriority };
            if (filtered != task && Attempt(() => Store.UpdateTask(filtered)) is { } updated) task = updated;
            var validLabelIds = Labels.Select(label => label.Id).ToHashSet();
            var filteredLabels = LabelFilter.Where(validLabelIds.Contains).ToList();
            if (filteredLabels.Count > 0)
            {
                if (Attempt(() => Store.SetTaskLabels(task.Id, filteredLabels)) is { } labeled) task = labeled;
            }
        }
        if (lane.ProjectId == SelectedProject?.Id) InsertLocally(task, atTop);
        else ReloadTasks();
        return true;
    }

    // The store indexes the whole lane after removing the moving task. A swimlane
    // slot counts only visible cards in one row, so anchor it to a neighboring card.
    public static int SwimlaneIndex(IReadOnlyList<string> lane, IReadOnlyList<string> cell, string moving, int slot)
    {
        slot = Math.Max(slot, 0);
        var original = IndexOf(lane, moving);
        if (original >= 0 && (cell.Count == 0 || IndexOf(cell, moving) == slot)) return original;
        var others = lane.Where(id => id != moving).ToList();
        var otherSet = others.ToHashSet(StringComparer.Ordinal);
        var visible = cell.Where(id => id != moving && otherSet.Contains(id)).ToList();
        if (visible.Count == 0) return original >= 0 ? original : others.Count;
        return slot >= visible.Count ? others.IndexOf(visible[^1]) + 1 : others.IndexOf(visible[slot]);
    }

    private static int IndexOf(IReadOnlyList<string> items, string value)
    {
        for (var i = 0; i < items.Count; i++)
        {
            if (items[i] == value) return i;
        }
        return -1;
    }

    /// Reassigns a swimlane's grouping field if needed, then moves the task within or into
    /// <paramref name="targetLane"/>. Aborts the move if reassignment fails, and rolls back
    /// the grouping field on a best-effort basis before reloading if the subsequent move fails.
    public bool MoveTaskInSwimlane(
        TaskItem task,
        Lane targetLane,
        IReadOnlyList<string> cellIds,
        int slot,
        SwimlaneGroup mode,
        Priority? targetPriority,
        string? sourceValueId,
        string? targetValueId,
        bool collapsedTarget = false)
    {
        var laneIds = TasksIn(targetLane).Select(item => item.Id).ToList();
        var originalIndex = laneIds.IndexOf(task.Id);
        var targetIndex = collapsedTarget
            ? (targetLane.Id != task.LaneId ? 0 : originalIndex)
            : SwimlaneIndex(laneIds, cellIds, task.Id, slot);

        TaskItem? reassignedTask = null;
        var changedLabels = false;
        var reassigned = true;
        switch (mode)
        {
            case SwimlaneGroup.Priority when targetPriority is { } p && task.Priority != p:
                reassignedTask = task with { Priority = p };
                reassigned = TrySave(reassignedTask, task);
                break;
            case SwimlaneGroup.Module when task.ModuleId != targetValueId:
                reassignedTask = task with { ModuleId = targetValueId };
                reassigned = TrySave(reassignedTask, task);
                break;
            case SwimlaneGroup.Label when sourceValueId != targetValueId:
                reassigned = TryMoveTaskToLabel(task, sourceValueId, targetValueId);
                changedLabels = reassigned;
                break;
        }
        if (!reassigned) return false;

        if (targetIndex >= 0 && targetIndex != originalIndex)
        {
            if (!TryMoveTask(task.Id, targetLane, targetIndex))
            {
                // Best-effort rollback so a failed lane move does not leave a partial swimlane reassignment behind.
                if (reassignedTask is not null)
                {
                    try { Store.UpdateTaskFrom(reassignedTask, task); }
                    catch (CoreException) { }
                }
                else if (changedLabels)
                {
                    try { Store.SetTaskLabels(task.Id, task.LabelIds); }
                    catch (CoreException) { }
                }
                ReloadTasks();
                return false;
            }
        }
        return true;
    }

    public void MoveTask(string taskId, Lane lane, int index) => TryMoveTask(taskId, lane, index);

    private bool TryMoveTask(string taskId, Lane lane, int index)
    {
        var targetIndex = Math.Max(index, 0);
        var previousStatus = Tasks.FirstOrDefault(item => item.Id == taskId)?.Status;
        if (Attempt(() => Store.MoveTask(taskId, lane.Id, targetIndex)) is not { } moved) return false;
        var doneChanged = previousStatus == TaskStatus.Done || moved.Status == TaskStatus.Done;
        if (lane.ProjectId != SelectedProject?.Id || !MoveLocally(moved, targetIndex, doneChanged)) ReloadTasks();
        return true;
    }

    public bool CanMoveTask(TaskItem task, int offset)
    {
        var order = LanesFor(task.ProjectId).ToList();
        var index = order.FindIndex(lane => lane.Id == task.LaneId);
        return index >= 0 && index + offset >= 0 && index + offset < order.Count;
    }

    public void MoveTaskByLanes(TaskItem task, int offset)
    {
        var order = LanesFor(task.ProjectId).ToList();
        var index = order.FindIndex(lane => lane.Id == task.LaneId);
        if (index < 0 || index + offset < 0 || index + offset >= order.Count) return;
        MoveTask(task.Id, order[index + offset], 0);
    }

    public void SetTaskStatus(TaskStatus status, TaskItem task)
    {
        var previousStatus = task.Status;
        if (Attempt(() => Store.SetTaskStatus(task.Id, status)) is not { } moved) return;
        var doneChanged = previousStatus == TaskStatus.Done || moved.Status == TaskStatus.Done;
        if (task.ProjectId != SelectedProject?.Id || !MoveLocally(moved, int.MaxValue, doneChanged)) ReloadTasks();
    }

    public void SetPriority(Priority priority, TaskItem task) => Save(task with { Priority = priority }, task);

    public void RenameTask(TaskItem task, string title)
    {
        if (RenamingTaskId == task.Id) RenamingTaskId = null;
        var trimmed = title.Trim();
        if (trimmed.Length == 0 || trimmed == task.Title) return;
        var edited = task with { Title = trimmed };
        if (Tasks.Any(item => item.Id == task.Id))
        {
            Save(edited, task);
        }
        else if (task.ProjectId != SelectedProject?.Id)
        {
            Attempt(() => Store.UpdateTaskFrom(task, edited));
        }
    }

    public void ClickTitle(TaskItem task)
    {
        if (SelectedTaskId == task.Id) RenamingTaskId = task.Id;
        else SelectedTaskId = task.Id;
    }

    /// Saves what an editor changed from <paramref name="baseTask"/>, the task as that editor last showed it:
    /// fields it didn't change keep what they are now in the store, so an edit that came in meanwhile (from an
    /// agent, the command, or the board) isn't put back.
    public void Save(TaskItem edited, TaskItem baseTask) => TrySave(edited, baseTask);

    private bool TrySave(TaskItem edited, TaskItem baseTask)
    {
        if (edited.Same(baseTask)) return true;
        if (edited.Title.Trim().Length == 0) return false;
        var list = Tasks.ToList();
        var index = list.FindIndex(item => item.Id == edited.Id);
        if (index < 0) return false;
        if (Attempt(() => Store.UpdateTaskFrom(baseTask, edited)) is not { } saved) return false;
        ReplaceLocally(saved, index);
        return true;
    }

    public void RequestDelete(TaskItem task)
    {
        if (Settings.Bool(SettingKey.ConfirmDeletes)) TaskPendingDeletion = task;
        else DeleteTask(task);
    }

    public void ArchiveTask(TaskItem task)
    {
        if (SelectedTaskId == task.Id) SelectedTaskId = null;
        Attempt(() => Store.ArchiveTask(task.Id));
        ReloadTasks();
        ReloadPins();
    }

    /// Hands a work item an agent holds back, so another agent can claim it. The app never claims.
    public void ReleaseTask(TaskItem task)
    {
        if (!task.AgentSession.Holds()) return;
        Attempt(() => Store.ReleaseTask(task.Id, task.Agent));
        ReloadTasks();
    }

    public void RestoreTask(TaskItem task)
    {
        Attempt(() => Store.RestoreTask(task.Id));
        ReloadTasks();
    }

    public List<TaskItem> ArchivedTasks(string projectId) => Attempt(() => Store.ArchivedTasks(projectId)) ?? new List<TaskItem>();

    public void DeleteTask(TaskItem task)
    {
        Attempt(() => Store.DeleteTask(task.Id));
        TaskPendingDeletion = null;
        ReloadTasks();
        ReloadPins();
    }


    public string? ExportJson() => Attempt(() => Store.ExportJson());

    public ImportSummary? ImportJson(string json, ImportMode mode)
    {
        var wasWelcome = IsShowingWelcome || creatingProjectFromWelcome;
        var summary = Attempt(() => Store.ImportJson(json, mode));
        Reload();
        if (summary is not null && wasWelcome && Projects.Count > 0)
        {
            creatingProjectFromWelcome = false;
            CompleteOnboarding();
            IsShowingWelcome = false;
            Destination = Destination.Project(Projects[0].Id);
            ProjectTab = ProjectTab.WorkItems;
        }
        return summary;
    }

    /// After an import: the attached files the store lacks, from beside the file or from the backups.
    public AttachmentCopies? RestoreAttachments(string importedFile)
    {
        var copies = Attempt(() => Store.RestoreAttachments(importedFile));
        ReloadTasks();
        return copies;
    }
}
