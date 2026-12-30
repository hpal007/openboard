using System.Text.Json;
using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using OpenBoard.Core;

namespace OpenBoard.App;

internal sealed partial class ConnectorPanel : UserControl
{
    private readonly ProjectStore store;
    private readonly Window owner;
    private readonly string? projectId;
    private readonly StackPanel cards = Ui.Column(12);
    private readonly TextBlock message = new() { TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true };
    private readonly Dictionary<string, Action<JsonElement>> status = new();
    private readonly DispatcherTimer poll = new() { Interval = TimeSpan.FromSeconds(1) };
    private ulong generation;
    private readonly HashSet<string> expanded = new();
    private readonly StackPanel body = Ui.Column(10);

    public ConnectorPanel(ProjectStore store, Window owner, string? projectId = null)
    {
        this.store = store;
        this.owner = owner;
        this.projectId = projectId;
        Content = body;
        if (projectId is null)
        {
            Loaded += (_, _) => poll.Start();
            Unloaded += (_, _) => poll.Stop();
            poll.Tick += (_, _) =>
            {
                try
                {
                    var current = store.Hub("generation").GetUInt64();
                    if (current == generation) return;
                    generation = current;
                    // Update run controls without overwriting unsaved settings.
                    foreach (var item in store.Hub("list").EnumerateArray())
                        if (status.TryGetValue(Text(item, "id"), out var update)) update(item);
                }
                catch (CoreException error) { message.Text = error.Message; }
            };
            var path = new TextBox { Header = "Connector folder", PlaceholderText = "Folder containing connector.json" };
            body.Children.Add(path);
            body.Children.Add(Ui.Row(8, Browse(path, "folder"), Ui.Button("Review installation", () => Review(path.Text.Trim())),
                Ui.Button("Refresh", Refresh)));
        }
        else body.Children.Add(Ui.Caption("Connector changes save immediately, even if you cancel project edits."));
        body.Children.Add(message);
        body.Children.Add(cards);
        Refresh();
    }

    private static string Text(JsonElement item, string key) => item.GetProperty(key).ToString();

    private static string Permissions(JsonElement info) => string.Join("\n",
        info.GetProperty("permissions").EnumerateArray().Select(p => Text(p, "name") + " — " + Text(p, "means")));

    private async void Review(string folder)
    {
        try
        {
            if (!Directory.Exists(folder)) { message.Text = "Select a connector folder first."; return; }
            var info = store.Hub("inspect", new JsonObject { ["folder"] = folder });
            var prompt = new ContentDialog
            {
                XamlRoot = XamlRoot, Title = Text(info, "name") + " " + Text(info, "version"),
                Content = $"This program runs with your user permissions. Only install code you trust.\n{folder}\n\n{Permissions(info)}",
                PrimaryButtonText = "Install or update", CloseButtonText = "Cancel"
            };
            if (await prompt.ShowAsync() == ContentDialogResult.Primary)
            {
                if (store.Hub("inspect", new JsonObject { ["folder"] = folder }).GetRawText() != info.GetRawText())
                    throw new InvalidOperationException("The connector changed. Review it again.");
                Execute("add", new JsonObject { ["folder"] = folder });
            }
        }
        catch (Exception error) { message.Text = error.Message; }
    }

    private void Refresh()
    {
        try
        {
            cards.Children.Clear();
            status.Clear();
            foreach (var info in store.Hub("list").EnumerateArray()) cards.Children.Add(Card(info));
            if (cards.Children.Count == 0) cards.Children.Add(Ui.Caption("No connectors installed."));
        }
        catch (CoreException error) { message.Text = error.Message; }
    }

    private async void Execute(string op, JsonObject args, bool refresh = true, Action? saved = null)
    {
        IsEnabled = false;
        message.Text = "Working…";
        try
        {
            var result = await Task.Run(() => store.Hub(op, args));
            message.Text = op switch
            {
                "check" or "action" => (result.GetProperty("ok").GetBoolean() ? "OK · " : "Failed · ") + Text(result, "message"),
                "log" => result.ToString(),
                "run" => "Run requested.",
                "remove" or "reset" when result.ToString().Length > 0 => result.ToString(),
                _ => "Saved"
            };
            saved?.Invoke();
            if (refresh) Refresh();
        }
        catch (Exception error) { message.Text = error.Message; }
        finally { IsEnabled = true; }
    }

    private FrameworkElement Card(JsonElement info)
    {
        var id = Text(info, "id");
        var scope = projectId is null ? info : store.Hub("project", new JsonObject { ["id"] = id, ["project_id"] = projectId });
        var enabled = scope.GetProperty("enabled").GetBoolean();
        var fields = Ui.Column(10);
        fields.Children.Add(Ui.Button(enabled ? "Disable" : "Enable",
            () => Execute("enable", new JsonObject { ["id"] = id, ["enabled"] = !enabled, ["project_id"] = projectId })));
        foreach (var field in info.GetProperty(projectId is null ? "settings" : "project_settings").EnumerateArray())
            fields.Children.Add(Editor(id, field, scope.GetProperty("values")));
        if (projectId is null) Global(fields, id, info);
        else if (info.GetProperty("project_settings").GetArrayLength() == 0)
            fields.Children.Add(Ui.Caption("This connector may use its own project selection in Settings."));
        var card = new Expander
        {
            IsExpanded = expanded.Contains(id),
            Header = Text(info, "name") + (enabled ? " · On" : " · Off") +
                (Text(info, "attention").Length == 0 ? "" : " · Needs attention"),
            Content = fields, HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch
        };
        card.Expanding += (_, _) => expanded.Add(id);
        card.Collapsed += (_, _) => expanded.Remove(id);
        return card;
    }

    private Button Browse(TextBox input, string kind) => Ui.Button("Browse…", async () =>
    {
        try
        {
            var hwnd = WinRT.Interop.WindowNative.GetWindowHandle(owner);
            if (kind == "folder")
            {
                var picker = new Windows.Storage.Pickers.FolderPicker();
                picker.FileTypeFilter.Add("*");
                WinRT.Interop.InitializeWithWindow.Initialize(picker, hwnd);
                if (await picker.PickSingleFolderAsync() is { } folder) input.Text = folder.Path;
            }
            else
            {
                var picker = new Windows.Storage.Pickers.FileOpenPicker();
                picker.FileTypeFilter.Add("*");
                WinRT.Interop.InitializeWithWindow.Initialize(picker, hwnd);
                if (await picker.PickSingleFileAsync() is { } file) input.Text = file.Path;
            }
        }
        catch (Exception error) { message.Text = error.Message; }
    });

    private FrameworkElement Editor(string id, JsonElement field, JsonElement values)
    {
        var key = Text(field, "key");
        var kind = Text(field, "kind");
        var value = values.EnumerateArray().FirstOrDefault(v => Text(v, "key") == key);
        var raw = value.ValueKind == JsonValueKind.Object ? Text(value, "value_json") : "";
        if (raw == "") raw = Text(field, "default_json");
        var current = "";
        if (raw != "")
        {
            using var parsed = JsonDocument.Parse(raw);
            current = parsed.RootElement.ToString();
        }
        var label = Text(field, "label") + (field.GetProperty("required").GetBoolean() ? " *" : "");
        var editor = Ui.Column(5, Ui.Caption(label));
        var help = Text(field, "help");
        if (help.Length > 0) editor.Children.Add(new TextBlock { Text = help, TextWrapping = TextWrapping.Wrap });
        Func<string> read;
        Action? afterSave = null;
        if (kind == "secret")
        {
            var password = new PasswordBox { PlaceholderText = value.ValueKind == JsonValueKind.Object &&
                value.GetProperty("secret_saved").GetBoolean() ? "Saved · enter to replace" : "Enter secret" };
            editor.Children.Add(password);
            read = () => password.Password;
            afterSave = () =>
            {
                password.Password = "";
                password.PlaceholderText = "Saved · enter to replace";
            };
        }
        else if (kind == "mapping")
        {
            var rows = new List<(TextBox From, TextBox To, ComboBox Choices)>();
            var list = Ui.Column(5);
            editor.Children.Add(list);
            var choices = new List<(string Label, string Value)>();
            void Fill(ComboBox picker)
            {
                picker.Items.Clear();
                foreach (var choice in choices)
                    picker.Items.Add(new ComboBoxItem { Content = choice.Label, Tag = choice.Value });
            }
            void Add(string from, string to)
            {
                var left = new TextBox { Text = from, PlaceholderText = "Source" };
                var right = new TextBox { Text = to, PlaceholderText = "Destination" };
                var pick = new ComboBox { PlaceholderText = "Choose" };
                Fill(pick);
                pick.SelectionChanged += (_, _) =>
                {
                    if (pick.SelectedItem is ComboBoxItem item) right.Text = (string)item.Tag;
                };
                var row = (left, right, pick);
                rows.Add(row);
                var remove = new Button { Content = "×" }.Tip("Remove mapping");
                var grid = Ui.Columns("*,*,auto,auto", left, right, pick, remove);
                remove.Click += (_, _) => { list.Children.Remove(grid); rows.Remove(row); };
                list.Children.Add(grid);
            }
            if (current.Length > 0)
            {
                try
                {
                    using var doc = JsonDocument.Parse(current);
                    if (doc.RootElement.ValueKind == JsonValueKind.Object)
                        foreach (var pair in doc.RootElement.EnumerateObject())
                            Add(pair.Name, pair.Value.ToString());
                }
                catch (JsonException) { editor.Children.Add(Ui.Caption("Invalid mapping. Clear it or replace the entries.")); }
            }
            editor.Children.Add(Ui.Row(6, Ui.Button("Add mapping", () => Add("", "")),
                Ui.Button("Load choices", async () =>
                {
                    try
                    {
                        var options = await Task.Run(() => store.Hub("options", new JsonObject { ["id"] = id, ["name"] = Text(field, "options_from") }));
                        choices.Clear();
                        foreach (var option in options.EnumerateArray())
                            choices.Add((Text(option, "label"), Text(option, "value")));
                        foreach (var row in rows) Fill(row.Choices);
                    }
                    catch (Exception error) { message.Text = error.Message; }
                })));
            read = () =>
            {
                var map = new JsonObject();
                foreach (var row in rows)
                {
                    var from = row.From.Text.Trim();
                    var to = row.To.Text.Trim();
                    if (from.Length == 0 || to.Length == 0 || map.ContainsKey(from))
                        throw new ArgumentException("Fill both columns and use each source once.");
                    map[from] = to;
                }
                return map.ToJsonString();
            };
        }
        else if (kind == "toggle")
        {
            var toggle = new ToggleSwitch { IsOn = bool.TryParse(current, out var on) && on };
            editor.Children.Add(toggle);
            read = () => toggle.IsOn ? "true" : "false";
        }
        else
        {
            if (kind == "list" && raw.StartsWith('['))
            {
                using var doc = JsonDocument.Parse(raw);
                current = string.Join(Environment.NewLine, doc.RootElement.EnumerateArray().Select(item => item.ToString()));
            }
            // AcceptsReturn comes first: a one-line box keeps only the first line of the text it's given.
            var input = new TextBox { AcceptsReturn = kind is "list" or "mapping", Text = current,
                PlaceholderText = Text(field, "placeholder") };
            editor.Children.Add(input);
            if (kind is "folder" or "file") editor.Children.Add(Browse(input, kind));
            read = () => input.Text;
            var source = Text(field, "options_from");
            var options = field.GetProperty("options").EnumerateArray().Select(x => x.ToString()).ToArray();
            if (kind == "project") options = store.Projects(false).Select(p => p.Key).ToArray();
            if (options.Length > 0 || source.Length > 0)
            {
                var picker = new ComboBox { PlaceholderText = "Choose a value" };
                foreach (var option in options) picker.Items.Add(new ComboBoxItem { Content = option, Tag = option });
                picker.SelectionChanged += (_, _) =>
                {
                    if (picker.SelectedItem is ComboBoxItem item) input.Text = (string)item.Tag;
                };
                editor.Children.Add(picker);
                if (source.Length > 0) editor.Children.Add(Ui.Button("Load choices", async () =>
                {
                    try
                    {
                        var choices = await Task.Run(() => store.Hub("options", new JsonObject { ["id"] = id, ["name"] = source }));
                        picker.Items.Clear();
                        foreach (var option in choices.EnumerateArray())
                            picker.Items.Add(new ComboBoxItem { Content = Text(option, "label"), Tag = Text(option, "value") });
                    }
                    catch (Exception error) { message.Text = error.Message; }
                }));
            }
        }
        editor.Children.Add(Ui.Row(6, Ui.Button("Save", () =>
        {
            string text;
            try { text = read(); }
            catch (ArgumentException error) { message.Text = error.Message; return; }
            if (kind == "secret" && text.Length == 0) return;
            Execute("set", new JsonObject { ["id"] = id, ["key"] = key, ["project_id"] = projectId, ["value_json"] = ConnectorField.Json(kind, text) }, false, afterSave);
        }), Ui.Button("Clear", () => Execute("set", new JsonObject { ["id"] = id, ["key"] = key, ["project_id"] = projectId }))));
        return editor;
    }

    private void Global(StackPanel fields, string id, JsonElement info)
    {
        fields.Children.Add(Ui.Caption(Text(info, "mode") + " · " + Text(info, "version")));
        fields.Children.Add(new TextBlock { Text = Permissions(info), TextWrapping = TextWrapping.Wrap });
        if (Text(info, "mode") == "schedule")
        {
            var interval = new TextBox { Header = "Interval or cron", Text = Text(info, "every") };
            var presets = new ComboBox { PlaceholderText = "Schedule presets" };
            foreach (var (label, value) in new[] { ("Every 5 minutes", "5m"), ("Every 15 minutes", "15m"),
                ("Hourly", "1h"), ("Daily at 9", "0 9 * * *"), ("Weekdays at 9", "0 9 * * 1-5") })
                presets.Items.Add(new ComboBoxItem { Content = label, Tag = value });
            presets.SelectionChanged += (_, _) =>
            {
                if (presets.SelectedItem is ComboBoxItem option) interval.Text = (string)option.Tag;
            };
            fields.Children.Add(presets);
            fields.Children.Add(interval);
            fields.Children.Add(Ui.Button("Set schedule", () => Execute("every", new JsonObject { ["id"] = id, ["every"] = interval.Text })));
        }
        var live = Ui.Column(8);
        fields.Children.Add(live);
        status[id] = snapshot => RenderRun(live, id, snapshot);
        RenderRun(live, id, info);
        foreach (var action in info.GetProperty("actions").EnumerateArray())
        {
            var path = Text(action, "input") == "" ? null : new TextBox { Header = Text(action, "input") + " path" };
            if (path != null) fields.Children.Add(Ui.Column(4, path, Browse(path, Text(action, "input"))));
            fields.Children.Add(Confirm(Text(action, "label"), () =>
                Execute("action", new JsonObject { ["id"] = id, ["action"] = Text(action, "id"), ["input"] = path?.Text })));
        }
        fields.Children.Add(Ui.Row(8, Confirm("Reset", () => Execute("reset", new JsonObject { ["id"] = id })),
            Confirm("Remove", () => Execute("remove", new JsonObject { ["id"] = id }))));
    }

    private void RenderRun(StackPanel fields, string id, JsonElement info)
    {
        fields.Children.Clear();
        var last = info.GetProperty("last_run");
        if (last.ValueKind == JsonValueKind.Object)
            fields.Children.Add(Ui.Caption(Text(last, "status") + " " + Text(last, "error")));
        fields.Children.Add(Ui.Caption(Text(info, "attention") + " " + Text(info, "live_status")));
        var running = info.GetProperty("running").GetBoolean();
        fields.Children.Add(Ui.Row(6,
            Ui.Button(running ? "Stop" : "Run now", () => Execute(running ? "cancel" : "run", new JsonObject { ["id"] = id }, false)),
            info.GetProperty("check").GetBoolean() ? Ui.Button("Validate", () => Execute("check", new JsonObject { ["id"] = id }, false)) : null,
            Ui.Button("View log", () => Execute("log", new JsonObject { ["id"] = id }, false))));
        var question = info.GetProperty("question");
        if (question.ValueKind == JsonValueKind.Object)
        {
            fields.Children.Add(new TextBlock { Text = Text(question, "title") + "\n" + Text(question, "message"), TextWrapping = TextWrapping.Wrap });
            foreach (var choice in question.GetProperty("choices").EnumerateArray())
                fields.Children.Add(Confirm(Text(choice, "label"), () => Execute("action", new JsonObject { ["id"] = id, ["action"] = Text(choice, "action") })));
        }
    }

    private Button Confirm(string label, Action action) => Ui.Button(label, async () =>
    {
        var prompt = new ContentDialog { XamlRoot = XamlRoot, Title = label + "?",
            Content = label is "Reset" or "Remove" ? "This clears saved settings and secrets." : "Run this connector action?",
            PrimaryButtonText = label, CloseButtonText = "Cancel" };
        try
        {
            if (await prompt.ShowAsync() == ContentDialogResult.Primary) action();
        }
        catch (Exception error) { message.Text = error.Message; }
    });
}
