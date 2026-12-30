using System.Text.Json;

namespace OpenBoard.Core;

public enum CoreErrorKind { Storage, NotFound, InvalidInput, Import, BadCall }

public sealed class CoreException : Exception
{
    public CoreException(CoreErrorKind kind, string message) : base(message) => Kind = kind;

    public CoreErrorKind Kind { get; }

    public string UserMessage => Kind == CoreErrorKind.NotFound ? L10n.Get("Error_NotFound") : Message;
}

public sealed class ProjectStore : IDisposable
{
    public const string InMemory = ":memory:";

    private readonly Native.StoreHandle handle;

    private ProjectStore(Native.StoreHandle handle) => this.handle = handle;

    public static ProjectStore Open(string path) => new(Native.Open(path));

    public static string DefaultPath() => Native.DefaultStorePath();

    public string CheckProjectKey(string key) =>
        Call<string>("check_project_key", new System.Text.Json.Nodes.JsonObject { ["key"] = key });

    public static string AgentGuide() => Native.Guide();

    public JsonElement Hub(string operation, System.Text.Json.Nodes.JsonObject? args = null) =>
        Call<JsonElement>("hub_" + operation, args);

    public void Dispose() => handle.Dispose();


    public List<Project> Projects(bool includeArchived) => Call<List<Project>>("projects", new { include_archived = includeArchived });
    public Project CreateProject(string name) => Call<Project>("create_project", new { name });
    public Project CreateProjectFrom(NewProject draft) => Call<Project>("create_project_from", new { draft });
    public string SuggestProjectKey(string name) => Call<string>("suggest_project_key", new { name });
    public Project RenameProject(string id, string name) => Call<Project>("rename_project", new { id, name });
    public Project UpdateProject(Project project) => Call<Project>("update_project", new { project });
    public Project SaveProjectLabels(Project project, IEnumerable<TaskLabel> edits, IEnumerable<string> deleted) =>
        Call<Project>("save_project_labels", new { project, edits, deleted });
    public List<Project> MoveProject(string id, int index) => Call<List<Project>>("move_project", new { id, index = Index(index) });
    public Project SetProjectArchived(string id, bool archived) => Call<Project>("set_project_archived", new { id, archived });
    public void DeleteProject(string id) => Run("delete_project", new { id });


    public List<TaskLabel> Labels(string projectId) => Call<List<TaskLabel>>("labels", new { project_id = projectId });
    public TaskLabel CreateLabel(string projectId, string name, string color) => Call<TaskLabel>("create_label", new { project_id = projectId, name, color });
    public TaskLabel UpdateLabel(TaskLabel label) => Call<TaskLabel>("update_label", new { label });
    public void DeleteLabel(string id) => Run("delete_label", new { id });
    public TaskItem SetTaskLabels(string taskId, IEnumerable<string> labelIds) => Call<TaskItem>("set_task_labels", new { task_id = taskId, label_ids = labelIds.ToList() });


    public List<Lane> Lanes(string projectId) => Call<List<Lane>>("lanes", new { project_id = projectId });
    public Lane CreateLane(string projectId, string name, TaskStatus status) => Call<Lane>("create_lane", new { project_id = projectId, name, status });
    public Lane RenameLane(string id, string name) => Call<Lane>("rename_lane", new { id, name });
    public Lane SetLaneStatus(string id, TaskStatus status) => Call<Lane>("set_lane_status", new { id, status });
    public List<Lane> MoveLane(string id, int index) => Call<List<Lane>>("move_lane", new { id, index = Index(index) });
    public void DeleteLane(string id, string moveTasksTo) => Run("delete_lane", new { id, move_tasks_to = moveTasksTo });


    public List<TaskItem> Tasks(string projectId) => Call<List<TaskItem>>("tasks", new { project_id = projectId });
    public TaskItem CreateTask(string laneId, string title, bool atTop, string? parentId = null) => Call<TaskItem>("create_task", new { lane_id = laneId, title, at_top = atTop, parent_id = parentId });
    public TaskItem UpdateTask(TaskItem task) => Call<TaskItem>("update_task_preserving_commit", new { task });
    public string Repository(string projectId) => Call<string>("project_repository", new { project_id = projectId });
    public void SetRepository(string projectId, string? path) => Run("set_project_repository", new { project_id = projectId, path });
    public TaskItem SetCommit(TaskItem task, string? id) => Call<TaskItem>("set_task_commit", new { task, commit_id = id });
    public CommitDetails CommitDetails(string projectId, string id) => Call<CommitDetails>("commit_details", new { project_id = projectId, id });
    public TaskItem UpdateTaskFrom(TaskItem baseTask, TaskItem edited) =>
        Call<TaskItem>("update_task_from", new { @base = baseTask, task = edited });
    public TaskItem MoveTask(string id, string laneId, int index) => Call<TaskItem>("move_task", new { id, lane_id = laneId, index = Index(index) });
    public TaskItem SetTaskStatus(string id, TaskStatus status) => Call<TaskItem>("set_task_status", new { id, status });
    public void DeleteTask(string id) => Run("delete_task", new { id });
    public TaskItem ArchiveTask(string id) => Call<TaskItem>("archive_task", new { id });
    public TaskItem RestoreTask(string id) => Call<TaskItem>("restore_task", new { id });
    public TaskItem ClaimTask(string id, string agent, bool force = false, string? claim = null) =>
        Call<TaskItem>("claim_task", new { id, agent, claim, force });
    public TaskItem ReleaseTask(string id, string? agent = null, string? claim = null) =>
        Call<TaskItem>("release_task", new { id, agent, claim });
    public TaskItem SetAgentSession(string id, AgentSession session, string? agent = null, string? claim = null) =>
        Call<TaskItem>("set_agent_session", new { id, session = session == AgentSession.None ? "" : session.ToString().ToLowerInvariant(), agent, claim });
    public List<TaskItem> ArchivedTasks(string projectId) => Call<List<TaskItem>>("archived_tasks", new { project_id = projectId });
    public List<TaskChange> TaskHistory(string taskId) => Call<List<TaskChange>>("task_history", new { task_id = taskId });
    public void RestoreChange(string change) => Run("restore_change", new { change });
    public List<TaskItem> Subtasks(string taskId) => Call<List<TaskItem>>("subtasks", new { task_id = taskId });

    public List<OutsideLink> OutsideLinks(string taskId) =>
        Call<List<OutsideLink>>("outside_links", new { task_id = taskId, connector = (string?)null });
    public List<ItemLink> ItemLinks(string? taskId = null) => Call<List<ItemLink>>("item_links", new { task_id = taskId });
    public ItemLink CreateItemLink(string sourceItem, LinkKind kind, string? targetItem, string? targetRef) =>
        Call<ItemLink>("create_item_link", new { source_item = sourceItem, kind, target_item = targetItem, target_ref = targetRef });
    public void DeleteItemLink(string id) => Run("delete_item_link", new { id });
    public List<string> BlockedTaskIds(string? projectId = null) => Call<List<string>>("blocked_task_ids", new { project_id = projectId });

    public List<Attachment> Attachments(string taskId) => Call<List<Attachment>>("attachments", new { task_id = taskId });
    public Attachment AddAttachment(string taskId, string sourcePath, string? filename = null) =>
        Call<Attachment>("add_attachment", new { task_id = taskId, source_path = sourcePath, filename });
    public void RemoveAttachment(string id) => Run("remove_attachment", new { id });
    public string AttachmentPath(string id) => NoteImages.NormalizeDisplayPath(Call<string>("attachment_path", new { id }));


    public SearchResults Search(string query, int limit) => Call<SearchResults>("search", new { query, limit = Index(limit) });
    public List<TaskItem> SearchTasks(string query, int limit) => Call<List<TaskItem>>("search_tasks", new { query, limit = Index(limit) });


    public List<Cycle> Cycles(string projectId) => Call<List<Cycle>>("cycles", new { project_id = projectId });
    public Cycle CreateCycle(string projectId, string name, string startDate, string endDate) =>
        Call<Cycle>("create_cycle", new { project_id = projectId, name, start_date = startDate, end_date = endDate });
    public Cycle UpdateCycle(Cycle cycle) => Call<Cycle>("update_cycle", new { cycle });
    public void DeleteCycle(string id) => Run("delete_cycle", new { id });


    public List<Module> Modules(string projectId) => Call<List<Module>>("modules", new { project_id = projectId });
    public Module CreateModule(string projectId, string name, string description) => Call<Module>("create_module", new { project_id = projectId, name, description });
    public Module UpdateModule(Module module) => Call<Module>("update_module", new { module });
    public Module SetModuleArchived(string id, bool archived) => Call<Module>("set_module_archived", new { id, archived });
    public void DeleteModule(string id) => Run("delete_module", new { id });


    public List<Pin> Pins(string projectId) => Call<List<Pin>>("pins", new { project_id = projectId });
    public Pin PinItem(PinKind kind, string itemId) => Call<Pin>("pin_item", new { kind, item_id = itemId });
    public void UnpinItem(PinKind kind, string itemId) => Run("unpin_item", new { kind, item_id = itemId });
    public List<Pin> MovePin(string id, int index) => Call<List<Pin>>("move_pin", new { id, index = Index(index) });


    public long DataVersion() => Call<long>("data_version", null);
    public string ExportJson() => Call<string>("export_json", null);
    public string ExportProjectJson(string projectId) => Call<string>("export_project_json", new { project_id = projectId });
    public ImportSummary ImportJson(string json, ImportMode mode) => Call<ImportSummary>("import_json", new { json, mode });
    public AttachmentCopies BackUpAttachments(bool copying) => Call<AttachmentCopies>("back_up_attachments", new { copying });
    public AttachmentCopies RestoreAttachments(string importedFile) =>
        Call<AttachmentCopies>("restore_attachments", new { imported_file = importedFile });


    private static uint Index(int value) => (uint)Math.Max(0, value);

    private void Run(string method, object? arguments)
    {
        var json = arguments is null ? null : JsonSerializer.Serialize(arguments, Json.Options);
        Native.Call(handle, method, json, utf8 => ParseAnswer<object>(method, utf8, expectValue: false));
    }

    private T Call<T>(string method, object? arguments)
    {
        var json = arguments is null ? null : JsonSerializer.Serialize(arguments, Json.Options);
        return Native.Call(handle, method, json, utf8 => ParseAnswer<T>(method, utf8, expectValue: true))!;
    }

    private static T? ParseAnswer<T>(string method, ReadOnlySpan<byte> utf8, bool expectValue)
    {
        var reader = new Utf8JsonReader(utf8);
        if (!reader.Read() || reader.TokenType != JsonTokenType.StartObject)
        {
            throw new CoreException(CoreErrorKind.Storage, $"The store answered {method} with something other than an object.");
        }
        var hasOk = false;
        T? value = default;
        while (reader.Read() && reader.TokenType != JsonTokenType.EndObject)
        {
            if (reader.TokenType != JsonTokenType.PropertyName) continue;
            if (reader.ValueTextEquals("error"u8))
            {
                if (!reader.Read() || reader.TokenType != JsonTokenType.StartObject)
                {
                    throw new CoreException(CoreErrorKind.Storage, "The store reported an error.");
                }
                string? kindText = null;
                string? message = null;
                while (reader.Read() && reader.TokenType != JsonTokenType.EndObject)
                {
                    if (reader.TokenType != JsonTokenType.PropertyName) continue;
                    if (reader.ValueTextEquals("kind"u8))
                    {
                        reader.Read();
                        kindText = reader.TokenType == JsonTokenType.String ? reader.GetString() : null;
                    }
                    else if (reader.ValueTextEquals("message"u8))
                    {
                        reader.Read();
                        message = reader.TokenType == JsonTokenType.String ? reader.GetString() : null;
                    }
                    else
                    {
                        reader.Skip();
                    }
                }
                var kind = kindText switch
                {
                    "not_found" => CoreErrorKind.NotFound,
                    "invalid_input" => CoreErrorKind.InvalidInput,
                    "import" => CoreErrorKind.Import,
                    "bad_call" => CoreErrorKind.BadCall,
                    _ => CoreErrorKind.Storage,
                };
                throw new CoreException(kind, message ?? "The store reported an error.");
            }
            if (reader.ValueTextEquals("ok"u8))
            {
                if (!reader.Read()) break;
                hasOk = true;
                if (expectValue && reader.TokenType != JsonTokenType.Null)
                {
                    value = JsonSerializer.Deserialize<T>(ref reader, Json.Options);
                }
                else
                {
                    reader.Skip();
                }
            }
            else
            {
                reader.Read();
                reader.Skip();
            }
        }
        if (expectValue && (!hasOk || value is null))
        {
            throw new CoreException(CoreErrorKind.Storage, $"The store answered {method} with nothing.");
        }
        return value;
    }
}
