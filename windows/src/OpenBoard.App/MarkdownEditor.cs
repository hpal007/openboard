using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Documents;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using OpenBoard.Core;
using Windows.ApplicationModel.DataTransfer;
using Windows.Storage;
using Windows.Storage.Pickers;
using Windows.Storage.Streams;
using Windows.System;
using Windows.UI;
using Windows.UI.Core;

namespace OpenBoard.App;

public sealed class MarkdownEditor
{
    private const string BodyFont = "Segoe UI Variable Text, Segoe UI";
    private const double BodySize = 14;

    private const long MaxPreviewImageBytes = 20 * 1024 * 1024;

    private readonly MainWindow shell;
    private readonly Func<string?> notesTaskId;

    private readonly Grid root = new();
    private readonly Grid body = new();
    private readonly StackPanel chrome = new() { Spacing = 4 };
    private readonly StackPanel toolbar = new() { Orientation = Orientation.Horizontal, Spacing = 2, Margin = new Thickness(0, 0, 0, 6) };
    private readonly Grid linkBar = new() { Visibility = Visibility.Collapsed, Margin = new Thickness(0, 0, 0, 6), ColumnSpacing = 6 };
    private readonly RichEditBox box = new()
    {
        AcceptsReturn = true,
        TextWrapping = TextWrapping.Wrap,
        IsSpellCheckEnabled = true,
        DisabledFormattingAccelerators = DisabledFormattingAccelerators.All,
        ClipboardCopyFormat = RichEditClipboardFormat.PlainText,
        Padding = new Thickness(10, 8, 10, 8),
    };
    private readonly Border preview = new() { Padding = new Thickness(11, 9, 11, 9), CornerRadius = new CornerRadius(4), MinHeight = 34 };
    private readonly List<(string Text, int Start, int Length)> undo = new();
    private readonly List<(string Text, int Start, int Length)> redo = new();
    private string text = "";
    private bool styling;
    private bool editing;
    private bool composing;
    private Button? linkButton;
    private TextBox? linkUrl;
    private int linkStart;
    private int linkLength;
    private int activeFrom = -1, activeTo = -1;
    private DateTime lastTyping;

    public event Action? Changed;
    public event Action? FocusLost;

    public FrameworkElement Element => root;
    public bool IsFocused => editing && box.FocusState != FocusState.Unfocused;
    public bool IsEditing => editing;
    public bool IsLinkBarOpen => linkBar.Visibility == Visibility.Visible;

    public void CancelLink()
    {
        HideLinkBar();
        if (editing) box.Focus(FocusState.Programmatic);
    }

    public void DismissLink()
    {
        if (!IsLinkBarOpen) return;
        HideLinkBar();
        if (box.FocusState != FocusState.Unfocused) return;
        editing = false;
        ShowMode();
    }

    public FrameworkElement DetachToolbar()
    {
        root.Children.Remove(chrome);
        Grid.SetRow(body, 0);
        return chrome;
    }

    public void EndEditing()
    {
        if (!editing && box.FocusState == FocusState.Unfocused) return;
        HideLinkBar();
        editing = false;
        ShowMode();
        root.IsTabStop = true;
        root.Focus(FocusState.Programmatic);
        FocusLost?.Invoke();
    }

    public string Placeholder
    {
        get => box.PlaceholderText;
        set => box.PlaceholderText = value;
    }

    public double MinEditorHeight
    {
        get => box.MinHeight;
        set
        {
            box.MinHeight = value;
            preview.MinHeight = value;
        }
    }

    public MarkdownEditor(MainWindow shell, Func<string?>? notesTaskId = null)
    {
        this.shell = shell;
        this.notesTaskId = notesTaskId ?? (() => shell.Model.SelectedTaskId);
        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        root.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        BuildToolbar();
        chrome.Children.Add(toolbar);
        chrome.Children.Add(linkBar);
        root.Children.Add(chrome);
        body.Children.Add(preview);
        body.Children.Add(box);
        Grid.SetRow(body, 1);
        root.Children.Add(body);
        box.Document.UndoLimit = 0;
        box.TextCompositionStarted += (_, _) => composing = true;
        box.TextCompositionEnded += (_, _) =>
        {
            composing = false;
            OnTextChanged();
        };
        box.TextChanged += (_, _) => OnTextChanged();
        box.SelectionChanged += (_, _) =>
        {
            if (!styling && !composing) RestyleIfCaretMoved();
        };
        box.GotFocus += (_, _) =>
        {
            editing = true;
            Restyle(force: true);
        };
        box.LostFocus += (_, _) =>
        {
            // Leaving the field ends a composition, sometimes before the box says so: keep its text.
            if (composing)
            {
                composing = false;
                OnTextChanged();
            }
            if (box.FocusState != FocusState.Unfocused) return;
            if (linkBar.Visibility == Visibility.Visible) return;
            editing = false;
            ShowMode();
            FocusLost?.Invoke();
        };
        box.Paste += OnPaste;
        box.PreviewKeyDown += OnKeyDown;
        preview.Tapped += (_, e) =>
        {
            if (e.OriginalSource is DependencyObject source && IsInteractive(source)) return;
            BeginEditing();
        };
        preview.AddHandler(UIElement.PointerPressedEvent, new PointerEventHandler(OnPreviewPressed), true);
        preview.AddHandler(UIElement.PointerReleasedEvent, new PointerEventHandler(OnPreviewReleased), true);
        preview.AddHandler(UIElement.PointerCanceledEvent, new PointerEventHandler((_, _) => ClearCheckPress()), true);
        preview.PointerEntered += (_, _) => preview.Background = Ui.SubtleSecondary;
        preview.PointerExited += (_, _) => preview.Background = Ui.Transparent;
        ShowMode();
    }

    public string Text
    {
        get => text;
        set
        {
            var normalized = value ?? "";
            if (normalized == text && (editing || preview.Child is not null)) return;
            composing = false;
            text = normalized;
            undo.Clear();
            redo.Clear();
            HideLinkBar();
            SetBoxText(text, text.Length, 0);
            ShowMode();
        }
    }


    public void RefreshTheme()
    {
        if (editing || text.Length == 0) Restyle(force: true);
        else RenderPreview();
    }

    private void ShowMode()
    {
        var showsEditor = editing || text.Length == 0;
        box.Opacity = showsEditor ? 1 : 0;
        box.IsHitTestVisible = showsEditor;
        box.IsTabStop = true;
        preview.Visibility = showsEditor ? Visibility.Collapsed : Visibility.Visible;
        if (!showsEditor) RenderPreview();
        else Restyle(force: true);
    }

    private void BeginEditing()
    {
        editing = true;
        ShowMode();
        box.Focus(FocusState.Pointer);
        box.Document.Selection.SetRange(text.Length, text.Length);
    }

    private static bool IsInteractive(DependencyObject source)
    {
        for (var node = source; node is not null; node = VisualTreeHelper.GetParent(node))
        {
            if (node is Microsoft.UI.Xaml.Controls.Primitives.ButtonBase or CheckBox or Hyperlink) return true;
            if (node is Border { Tag: ValueTuple<int, int> }) return true;
            if (node is Border { Tag: "image" }) return true;
            if (node is Border { Tag: "preview" }) return false;
        }
        return false;
    }


    private string BoxText()
    {
        box.Document.GetText(TextGetOptions.None, out var raw);
        if (raw.EndsWith('\r')) raw = raw[..^1];
        return raw.Replace("\r\n", "\n").Replace('\r', '\n');
    }

    private void SetBoxText(string value, int start, int length)
    {
        styling = true;
        try
        {
            box.Document.SetText(TextSetOptions.None, value);
            box.Document.Selection.SetRange(start, start + length);
        }
        finally
        {
            styling = false;
        }
        activeFrom = activeTo = -1;
        Restyle(force: true);
    }

    private void OnTextChanged()
    {
        if (styling || composing) return;
        var current = BoxText();
        if (current == text) return;
        var now = DateTime.UtcNow;
        if (undo.Count == 0 || now - lastTyping > TimeSpan.FromSeconds(1)) Remember(undo, text);
        lastTyping = now;
        redo.Clear();
        text = current;
        activeFrom = activeTo = -1;
        Restyle(force: true);
        Changed?.Invoke();
    }

    private void Remember(List<(string, int, int)> stack, string value)
    {
        var selection = box.Document.Selection;
        stack.Add((value, Math.Min(selection.StartPosition, value.Length), 0));
        if (stack.Count > 200) stack.RemoveAt(0);
    }

    private void Replace(string value, int start, int length)
    {
        Remember(undo, text);
        redo.Clear();
        lastTyping = DateTime.MinValue;
        text = value;
        SetBoxText(value, start, length);
        Changed?.Invoke();
    }

    private void Step(List<(string Text, int Start, int Length)> from, List<(string Text, int Start, int Length)> to)
    {
        if (from.Count == 0) return;
        var (value, start, length) = from[^1];
        from.RemoveAt(from.Count - 1);
        Remember(to, text);
        text = value;
        lastTyping = DateTime.MinValue;
        SetBoxText(value, Math.Min(start, value.Length), length);
        Changed?.Invoke();
    }

    private async void OnPaste(object sender, TextControlPasteEventArgs e)
    {
        e.Handled = true;
        var content = Clipboard.GetContent();
        if (!content.Contains(StandardDataFormats.Text)) return;
        var pasted = (await content.GetTextAsync()).Replace("\r\n", "\n").Replace('\r', '\n');
        var selection = box.Document.Selection;
        var start = Math.Min(selection.StartPosition, text.Length);
        var end = Math.Min(selection.EndPosition, text.Length);
        Replace(text[..start] + pasted + text[end..], start + pasted.Length, 0);
    }

    private static bool IsDown(VirtualKey key) =>
        Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(key).HasFlag(CoreVirtualKeyStates.Down);

    private void OnKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (composing) return;
        if (e.Key == VirtualKey.Escape && editing)
        {
            if (linkBar.Visibility == Visibility.Visible)
            {
                HideLinkBar();
                box.Focus(FocusState.Programmatic);
                e.Handled = true;
                return;
            }
            EndEditing();
            e.Handled = true;
            return;
        }
        var ctrl = IsDown(VirtualKey.Control);
        var shift = IsDown(VirtualKey.Shift);
        if (!ctrl || IsDown(VirtualKey.Menu)) return;
        var selection = box.Document.Selection;
        var start = Math.Min(selection.StartPosition, text.Length);
        var length = Math.Min(selection.EndPosition, text.Length) - start;
        switch (e.Key)
        {
            case VirtualKey.B:
            case VirtualKey.I:
                WrapSelection(e.Key == VirtualKey.B ? "**" : "*");
                e.Handled = true;
                break;
            case VirtualKey.K when shift:
                ShowLinkBar();
                e.Handled = true;
                break;
            case VirtualKey.Z when !shift:
                Step(undo, redo);
                e.Handled = true;
                break;
            case VirtualKey.Y:
            case VirtualKey.Z when shift:
                Step(redo, undo);
                e.Handled = true;
                break;
            case VirtualKey.U:
                e.Handled = true;
                break;
        }
    }


    private (int From, int To) ActiveLines()
    {
        var selection = box.Document.Selection;
        var start = Math.Min(selection.StartPosition, text.Length);
        var end = Math.Min(selection.EndPosition, text.Length);
        var from = text.LastIndexOf('\n', Math.Max(0, start - 1)) + 1;
        if (start == 0) from = 0;
        var to = text.IndexOf('\n', end);
        return (from, to < 0 ? text.Length : to);
    }

    private void RestyleIfCaretMoved()
    {
        var (from, to) = ActiveLines();
        if (from == activeFrom && to == activeTo) return;
        Restyle(force: true);
    }

    private static Color ColorOf(MdColor color) => color switch
    {
        MdColor.Secondary => ((SolidColorBrush)Ui.TextSecondary).Color,
        MdColor.Tertiary => ((SolidColorBrush)Ui.TextTertiary).Color,
        MdColor.Accent or MdColor.Link => ((SolidColorBrush)Ui.AccentText).Color,
        MdColor.Purple => Ui.Token("purple"),
        MdColor.Pink => Ui.Token("pink"),
        MdColor.Teal => Ui.Token("teal"),
        MdColor.Blue => Ui.Token("blue"),
        MdColor.Orange => Ui.Token("orange"),
        _ => Ui.Token("red"),
    };

    private static Brush BrushOf(MdColor color) => Ui.Solid(ColorOf(color));

    private void Restyle(bool force)
    {
        if (!force || composing) return;
        var document = box.Document;
        styling = true;
        try
        {
            var selection = document.Selection;
            var start = Math.Min(selection.StartPosition, text.Length);
            var length = Math.Min(selection.EndPosition, text.Length) - start;
            (activeFrom, activeTo) = ActiveLines();
            var result = MarkdownStyler.Style(text, editing ? start : null, length);
            document.BatchDisplayUpdates();
            var all = document.GetRange(0, text.Length + 1);
            var format = all.CharacterFormat;
            format.Name = BodyFont;
            format.Size = (float)BodySize;
            format.Bold = FormatEffect.Off;
            format.Italic = FormatEffect.Off;
            format.Strikethrough = FormatEffect.Off;
            format.Hidden = FormatEffect.Off;
            format.ForegroundColor = Ui.TextPrimaryColor;
            format.BackgroundColor = Microsoft.UI.Colors.Transparent;
            all.ParagraphFormat.SpaceAfter = 2;
            all.ParagraphFormat.SetIndents(0, 0, 0);
            var codeBackground = Ui.IsDark ? Ui.Argb(0x22, 0xFF, 0xFF, 0xFF) : Ui.Argb(0x10, 0, 0, 0);
            foreach (var line in result.Lines)
            {
                var range = document.GetRange(line.Start, line.Start + line.Length);
                if (line.HeadingLevel > 0)
                {
                    range.CharacterFormat.Size = (float)MarkdownStyler.HeadingSizes[line.HeadingLevel - 1];
                    range.CharacterFormat.Bold = FormatEffect.On;
                }
                if (line.CodeBlock > 0)
                {
                    range.CharacterFormat.Name = Ui.MonoFont;
                    range.CharacterFormat.Size = 13;
                    range.CharacterFormat.BackgroundColor = codeBackground;
                }
                if (line.IsQuote) range.CharacterFormat.ForegroundColor = ((SolidColorBrush)Ui.TextSecondary).Color;
                if (line.IsRule && !line.IsActive) range.CharacterFormat.ForegroundColor = ((SolidColorBrush)Ui.TextTertiary).Color;
                if (line.Symbol != MdSymbol.None && !line.IsActive)
                {
                    var marker = document.GetRange(line.Start, line.Start + line.SymbolLength);
                    marker.CharacterFormat.ForegroundColor = ((SolidColorBrush)Ui.AccentText).Color;
                    marker.CharacterFormat.Bold = FormatEffect.On;
                }
                if (!line.IsActive && (line.Symbol != MdSymbol.None || line.IsNumbered))
                {
                    var indent = 18f + IndentOf(line) * 12f;
                    document.GetRange(line.Start, line.Start + line.Length).ParagraphFormat.SetIndents(indent, 0, 0);
                }
            }
            foreach (var span in result.Spans)
            {
                if (span.Length <= 0) continue;
                var range = document.GetRange(span.Start, span.Start + span.Length);
                var character = range.CharacterFormat;
                if (span.Style.HasFlag(MdStyle.Hidden)) character.Hidden = FormatEffect.On;
                if (span.Style.HasFlag(MdStyle.Bold)) character.Bold = FormatEffect.On;
                if (span.Style.HasFlag(MdStyle.Italic)) character.Italic = FormatEffect.On;
                if (span.Style.HasFlag(MdStyle.Strike)) character.Strikethrough = FormatEffect.On;
                if (span.Style.HasFlag(MdStyle.Code))
                {
                    character.Name = Ui.MonoFont;
                    character.Size = 13;
                    character.BackgroundColor = codeBackground;
                }
                if (span.Style.HasFlag(MdStyle.Mono)) character.Name = Ui.MonoFont;
                if (span.Style.HasFlag(MdStyle.Small)) character.Size = 11;
                if (span.Color is { } color) character.ForegroundColor = ColorOf(color);
                if (span.Link is not null) character.Underline = UnderlineType.Single;
            }
            document.ApplyDisplayUpdates();
            ApplyHangingIndents(document, result.Lines);
        }
        finally
        {
            styling = false;
        }
    }


    private void RenderPreview()
    {
        var result = MarkdownStyler.Style(text, null);
        var column = new StackPanel { Spacing = 2 };
        var lines = result.Lines;
        for (var index = 0; index < lines.Count; index++)
        {
            var line = lines[index];
            if (line.CodeBlock > 0)
            {
                var block = line.CodeBlock;
                var codeLines = new List<MdLine>();
                var language = line.Language;
                while (index < lines.Count && lines[index].CodeBlock == block)
                {
                    if (!lines[index].IsFence) codeLines.Add(lines[index]);
                    else if (lines[index].Language.Length > 0) language = lines[index].Language;
                    index++;
                }
                index--;
                column.Children.Add(CodePanel(result, codeLines, language, result.CodeBlocks.GetValueOrDefault(block, "")));
                continue;
            }
            if (line.IsRule)
            {
                column.Children.Add(new Border { Height = 1, Background = Ui.Divider, Margin = new Thickness(0, 8, 0, 8) });
                continue;
            }
            if (line.Length == 0)
            {
                column.Children.Add(new Border { Height = 8 });
                continue;
            }
            column.Children.Add(LineView(result, line));
        }
        preview.Tag = "preview";
        preview.Child = column;
        preview.Background = Ui.Transparent;
    }

    private FrameworkElement LineView(MdResult result, MdLine line)
    {
        var images = MarkdownStyler.Images(text, line.Start, line.Start + line.Length);
        var from = line.Start + PrefixLength(line);
        FrameworkElement content = images.Count == 0
            ? TextLine(result, line, from, line.Start + line.Length)
            : LineWithImages(result, line, images, from);

        var indent = IndentOf(line);
        if (line.Symbol is MdSymbol.Bullet)
        {
            content = ListRow(indent, Ui.Text("•", 16, FontWeights.SemiBold, Ui.TextSecondary).Align(HorizontalAlignment.Center, VerticalAlignment.Top).Margin(0, 1, 0, 0), content);
        }
        else if (line.IsNumbered)
        {
            var marker = text.Substring(line.Start, line.HangLength).Trim();
            content = ListRow(indent, Ui.Text(marker, BodySize, null, Ui.TextSecondary).Align(HorizontalAlignment.Right, VerticalAlignment.Top).Margin(0, 1, 0, 0), content);
        }
        else if (line.Symbol is MdSymbol.Unchecked or MdSymbol.Checked)
        {
            var done = line.Symbol == MdSymbol.Checked;
            var check = new Button
            {
                Width = 16,
                Height = 16,
                MinWidth = 0,
                MinHeight = 0,
                Padding = new Thickness(0),
                Margin = new Thickness(0, 2, 0, 0),
                CornerRadius = new CornerRadius(3),
                BorderThickness = new Thickness(1),
                BorderBrush = done ? Ui.Accent : Ui.ControlStrong,
                Background = done ? Ui.Accent : Ui.Transparent,
                VerticalAlignment = VerticalAlignment.Top,
                AllowFocusOnInteraction = false,
                Content = done ? Ui.Icon("", 10, Ui.Solid(Microsoft.UI.Colors.White)) : null,
            }.Id($"notes-check-{line.Start}");
            var start = line.Start;
            var checkIndex = line.CheckIndex;
            check.IsHitTestVisible = false;
            check.Click += (_, _) =>
            {
                if (checkToggled)
                {
                    checkToggled = false;
                    return;
                }
                ToggleCheck(start, checkIndex);
            };
            var hit = new Border
            {
                Width = 18,
                Height = 28,
                Background = Ui.Transparent,
                Tag = (start, checkIndex),
                Child = check,
                VerticalAlignment = VerticalAlignment.Top,
            };
            content = ListRow(indent, hit, content);
        }
        if (line.IsQuote)
        {
            return new Border
            {
                Child = content,
                BorderBrush = Ui.ControlStrong,
                BorderThickness = new Thickness(3, 0, 0, 0),
                Padding = new Thickness(10, 2, 0, 2),
                Margin = new Thickness(0, 2, 0, 2),
            };
        }
        return content;
    }

    private static int PrefixLength(MdLine line) =>
        line.Symbol != MdSymbol.None ? line.SymbolLength : line.IsNumbered ? line.HangLength : 0;

    private FrameworkElement LineWithImages(MdResult result, MdLine line, List<(int Start, int Length, string Alt, string Source)> images, int from)
    {
        if (images.Count == 1 && line.ImageSource is not null && line.Symbol == MdSymbol.None && !line.IsNumbered && !line.IsQuote && line.HeadingLevel == 0)
        {
            return ImageView(images[0].Source, images[0].Alt);
        }
        var stack = new StackPanel { Spacing = 2 };
        var cursor = from;
        foreach (var image in images)
        {
            if (HasVisibleText(result, cursor, image.Start))
            {
                stack.Children.Add(TextLine(result, line, cursor, image.Start));
            }
            stack.Children.Add(ImageView(image.Source, image.Alt));
            cursor = image.Start + image.Length;
        }
        if (HasVisibleText(result, cursor, line.Start + line.Length))
        {
            stack.Children.Add(TextLine(result, line, cursor, line.Start + line.Length));
        }
        if (stack.Children.Count != 1) return stack;
        var only = (FrameworkElement)stack.Children[0];
        stack.Children.RemoveAt(0);
        return only;
    }

    private bool HasVisibleText(MdResult result, int from, int to)
    {
        if (to <= from) return false;
        var hidden = new bool[to - from];
        foreach (var span in result.Spans)
        {
            if (!span.Style.HasFlag(MdStyle.Hidden)) continue;
            var start = Math.Max(span.Start, from);
            var end = Math.Min(span.Start + span.Length, to);
            for (var i = start; i < end; i++) hidden[i - from] = true;
        }
        for (var i = from; i < to; i++)
        {
            if (!hidden[i - from] && !char.IsWhiteSpace(text[i])) return true;
        }
        return false;
    }

    private TextBlock TextLine(MdResult result, MdLine line, int from, int to)
    {
        var block = new TextBlock
        {
            TextWrapping = TextWrapping.Wrap,
            FontSize = BodySize,
            LineHeight = 20,
            Foreground = line.IsQuote ? Ui.TextSecondary : Ui.TextPrimary,
        };
        if (line.HeadingLevel > 0)
        {
            block.FontSize = MarkdownStyler.HeadingSizes[line.HeadingLevel - 1];
            block.LineHeight = block.FontSize + 6;
            block.FontWeight = FontWeights.SemiBold;
            block.Margin = new Thickness(0, line.Start == 0 ? 0 : 8, 0, 4);
        }
        AddRuns(block.Inlines, result, from, to);
        if (line.Symbol == MdSymbol.Checked) block.Foreground = Ui.TextSecondary;
        return block;
    }

    private void ApplyHangingIndents(RichEditTextDocument document, IReadOnlyList<MdLine> lines)
    {
        foreach (var line in lines)
        {
            if (line.HangLength <= 0) continue;
            if (!line.IsActive && (line.Symbol != MdSymbol.None || line.IsNumbered)) continue;
            var markerWidth = HangingIndentPoints(document, line);
            var range = document.GetRange(line.Start, line.Start + line.Length);
            if (line.IsQuote && !line.IsActive) range.ParagraphFormat.SetIndents(0, markerWidth, 0);
            else range.ParagraphFormat.SetIndents(-markerWidth, markerWidth, 0);
        }
    }

    private float HangingIndentPoints(RichEditTextDocument document, MdLine line)
    {
        var scale = (float)(BodySize / 14.0);
        if (!line.IsActive && line.IsQuote) return 12f * scale;
        var end = Math.Min(line.Start + line.HangLength, text.Length);
        if (editing && box.ActualWidth > 0 && end > line.Start)
        {
            try
            {
                var startRange = document.GetRange(line.Start, line.Start);
                var endRange = document.GetRange(end, end);
                startRange.GetRect(PointOptions.ClientCoordinates, out var startRect, out _);
                endRange.GetRect(PointOptions.ClientCoordinates, out var endRect, out _);
                var measuredDips = endRect.X - startRect.X;
                if (measuredDips > 1.0 && Math.Abs(endRect.Y - startRect.Y) < BodySize)
                {
                    return (float)(measuredDips * 72.0 / 96.0);
                }
            }
            catch (System.Runtime.InteropServices.COMException)
            {
                // RichEditBox can throw before first layout; fall back to scaled character widths.
            }
        }
        var prefix = text.Substring(line.Start, Math.Min(line.HangLength, text.Length - line.Start));
        float width = 0f;
        foreach (var ch in prefix)
        {
            width += ch switch
            {
                '\t' => 14f,
                ' ' => 3.5f,
                '.' or ')' or '-' or '*' or '+' or '[' or ']' => 4.5f,
                _ => 6.5f,
            };
        }
        return Math.Max(width * scale, 12f * scale);
    }

    private void AddRuns(InlineCollection inlines, MdResult result, int from, int to)
    {
        if (to <= from) return;
        var styles = new MdStyle[to - from];
        var colors = new MdColor?[to - from];
        var links = new string?[to - from];
        foreach (var span in result.Spans)
        {
            var start = Math.Max(span.Start, from);
            var end = Math.Min(span.Start + span.Length, to);
            for (var i = start; i < end; i++)
            {
                styles[i - from] |= span.Style;
                if (span.Color is not null) colors[i - from] = span.Color;
                if (span.Link is not null) links[i - from] = span.Link;
            }
        }
        var position = from;
        while (position < to)
        {
            var style = styles[position - from];
            var color = colors[position - from];
            var link = links[position - from];
            var end = position + 1;
            while (end < to && styles[end - from] == style && colors[end - from] == color && links[end - from] == link) end++;
            if (!style.HasFlag(MdStyle.Hidden))
            {
                var run = new Run { Text = text[position..end] };
                if (style.HasFlag(MdStyle.Bold)) run.FontWeight = FontWeights.SemiBold;
                if (style.HasFlag(MdStyle.Italic)) run.FontStyle = Windows.UI.Text.FontStyle.Italic;
                if (style.HasFlag(MdStyle.Strike)) run.TextDecorations = Windows.UI.Text.TextDecorations.Strikethrough;
                if (style.HasFlag(MdStyle.Code) || style.HasFlag(MdStyle.Mono))
                {
                    run.FontFamily = Ui.Mono;
                    run.FontSize = 13;
                    if (style.HasFlag(MdStyle.Code) && color is null) run.Foreground = BrushOf(MdColor.Pink);
                }
                if (style.HasFlag(MdStyle.Small)) run.FontSize = 11;
                if (color is { } value) run.Foreground = BrushOf(value);
                if (link is not null && Uri.TryCreate(link, UriKind.Absolute, out var uri) && uri.Scheme is "http" or "https" or "mailto")
                {
                    var hyperlink = new Hyperlink { NavigateUri = uri };
                    hyperlink.Inlines.Add(run);
                    inlines.Add(hyperlink);
                }
                else
                {
                    inlines.Add(run);
                }
            }
            position = end;
        }
    }

    private FrameworkElement CodePanel(MdResult result, List<MdLine> lines, string language, string code)
    {
        var body = new StackPanel();
        foreach (var line in lines)
        {
            var block = new TextBlock { FontFamily = Ui.Mono, FontSize = 13, Foreground = Ui.TextPrimary, TextWrapping = TextWrapping.Wrap };
            AddRuns(block.Inlines, result, line.Start, line.Start + line.Length);
            if (line.Length == 0) block.Text = " ";
            body.Children.Add(block);
        }
        var copy = new Button
        {
            Content = Ui.Row(6, Ui.Icon("", 12), Ui.Text("Copy", 12)),
            Padding = new Thickness(8, 3, 8, 3),
            Background = Ui.Transparent,
            BorderThickness = new Thickness(0),
        }.Tip("Copy code").Id("notes-copy-code");
        copy.Click += async (_, _) =>
        {
            var package = new DataPackage();
            package.SetText(code);
            Clipboard.SetContent(package);
            copy.Content = Ui.Row(6, Ui.Icon("", 12), Ui.Text("Copied", 12));
            await Task.Delay(1500);
            copy.Content = Ui.Row(6, Ui.Icon("", 12), Ui.Text("Copy", 12));
        };
        var header = Ui.Columns("*,auto", Ui.Caption(language.Length == 0 ? "code" : language, Ui.TextTertiary).Align(vertical: VerticalAlignment.Center), copy);
        return new Border
        {
            Child = Ui.Column(4, header, body),
            Background = Ui.IsDark ? Ui.Solid(Ui.Argb(0x26, 0xFF, 0xFF, 0xFF)) : Ui.Solid(Ui.Argb(0x0B, 0, 0, 0)),
            BorderBrush = Ui.CardStroke,
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(8),
            Padding = new Thickness(MarkdownStyler.CodePadding, 6, 6, MarkdownStyler.CodePadding),
            Margin = new Thickness(0, 4, 0, 4),
        };
    }

    private void BuildToolbar()
    {
        toolbar.Children.Add(Tool("B", "Bold (Ctrl+B)", () => WrapSelection("**")));
        toolbar.Children.Add(Tool("I", "Italic (Ctrl+I)", () => WrapSelection("*")));
        var size = new Button
        {
            Content = "Size",
            Padding = new Thickness(8, 2, 8, 2),
            MinWidth = 0,
            MinHeight = 28,
        }.Tip("Text size").Id("notes-size");
        var menu = new MenuFlyout();
        foreach (var (label, level) in new[] { ("Body", 0), ("Heading 1", 1), ("Heading 2", 2), ("Heading 3", 3) })
        {
            var item = new MenuFlyoutItem { Text = label };
            item.Click += (_, _) => ApplyHeading(level);
            menu.Items.Add(item);
        }
        size.Flyout = menu;
        toolbar.Children.Add(size);
        toolbar.Children.Add(Tool("•", "Bulleted list", () => ApplyList("- ")));
        toolbar.Children.Add(Tool("1.", "Numbered list", () => ApplyList("1. ")));
        linkButton = Tool("Link", "Add link (Ctrl+Shift+K)", ShowLinkBar);
        toolbar.Children.Add(linkButton);
        toolbar.Children.Add(Tool("Image", "Add image", () => _ = InsertImage()));
        BuildLinkBar();
    }

    private void BuildLinkBar()
    {
        linkBar.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        linkBar.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        linkBar.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        linkUrl = new TextBox { PlaceholderText = "https://", Text = "https://" }.Id("notes-link-url");
        var add = new Button { Content = "Add" }.Id("notes-link-add");
        var cancel = new Button { Content = "Cancel" }.Id("notes-link-cancel");
        add.Click += (_, _) => ApplyLink();
        cancel.Click += (_, _) =>
        {
            HideLinkBar();
            box.Focus(FocusState.Programmatic);
        };
        linkUrl.KeyDown += (_, e) =>
        {
            if (e.Key == VirtualKey.Enter)
            {
                e.Handled = true;
                ApplyLink();
            }
            else if (e.Key == VirtualKey.Escape)
            {
                e.Handled = true;
                HideLinkBar();
                box.Focus(FocusState.Programmatic);
            }
        };
        Grid.SetColumn(add, 1);
        Grid.SetColumn(cancel, 2);
        linkBar.Children.Add(linkUrl);
        linkBar.Children.Add(add);
        linkBar.Children.Add(cancel);
    }

    private static Button Tool(string label, string tip, Action click)
    {
        var button = new Button
        {
            Content = label,
            Padding = new Thickness(8, 2, 8, 2),
            MinWidth = 28,
            MinHeight = 28,
        }.Tip(tip);
        button.Click += (_, _) => click();
        return button;
    }

    private void EnsureEditing()
    {
        if (editing) return;
        BeginEditing();
    }

    private (int Start, int Length) Selection()
    {
        var selection = box.Document.Selection;
        var start = Math.Min(selection.StartPosition, text.Length);
        var end = Math.Min(selection.EndPosition, text.Length);
        return (start, Math.Max(0, end - start));
    }

    private void WrapSelection(string marker)
    {
        EnsureEditing();
        var (start, length) = Selection();
        var wrapped = MarkdownStyler.Wrap(text, start, length, marker);
        Replace(wrapped.Text, wrapped.SelectionStart, wrapped.SelectionLength);
        box.Focus(FocusState.Programmatic);
    }

    private (int Start, int Length, string Line) CurrentLine()
    {
        var (start, _) = Selection();
        var from = start == 0 ? 0 : text.LastIndexOf('\n', start - 1) + 1;
        var to = text.IndexOf('\n', start);
        if (to < 0) to = text.Length;
        return (from, to - from, text[from..to]);
    }

    private void ReplaceLine(Func<string, string> change)
    {
        EnsureEditing();
        var (from, length, line) = CurrentLine();
        var next = change(line);
        Replace(text[..from] + next + text[(from + length)..], from + next.Length, 0);
        box.Focus(FocusState.Programmatic);
    }

    private void ApplyHeading(int level) => ReplaceLine(line => MarkdownStyler.SetHeading(line, level));

    private void ApplyList(string marker) => ReplaceLine(line => MarkdownStyler.SetList(line, marker));

    private void ShowLinkBar()
    {
        EnsureEditing();
        (linkStart, linkLength) = Selection();
        linkUrl!.Text = "https://";
        linkBar.Visibility = Visibility.Visible;
        linkUrl.Focus(FocusState.Programmatic);
        linkUrl.SelectAll();
    }

    private void HideLinkBar() => linkBar.Visibility = Visibility.Collapsed;

    private void ApplyLink()
    {
        var target = linkUrl?.Text.Trim() ?? "";
        HideLinkBar();
        if (target.Length == 0 || target == "https://") return;
        var label = linkLength > 0 ? text.Substring(linkStart, linkLength) : "";
        var markup = MarkdownStyler.LinkMarkup(label, target);
        Replace(text[..linkStart] + markup + text[(linkStart + linkLength)..], linkStart + markup.Length, 0);
        box.Focus(FocusState.Programmatic);
    }

    private async Task InsertImage()
    {
        EnsureEditing();
        if (notesTaskId() is not { } taskId)
        {
            shell.ShowError("Create the work item before adding an image.");
            return;
        }
        var picker = new FileOpenPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, shell.Handle);
        foreach (var ext in NoteImages.SupportedExtensions) picker.FileTypeFilter.Add(ext);
        var file = await picker.PickSingleFileAsync();
        if (file is null) return;
        var local = await PickerPath.LocalAsync(file);
        if (local is null)
        {
            shell.ShowError("Could not read the selected image.");
            return;
        }
        try
        {
            var added = shell.Model.AddAttachment(taskId, local.Value.Path, file.Name);
            if (added is null) return;
            var markup = NoteImages.MarkdownSnippet(added.Filename, added.StorageKey);
            var (start, length) = Selection();
            var prefix = start > 0 && text[start - 1] != '\n' ? "\n" : "";
            var suffix = start + length < text.Length && text[start + length] != '\n' ? "\n" : "";
            var inserted = prefix + markup + suffix;
            Replace(text[..start] + inserted + text[(start + length)..], start + inserted.Length, 0);
            box.Focus(FocusState.Programmatic);
        }
        finally
        {
            PickerPath.DeleteTemporary(local.Value.Path, local.Value.Temporary);
        }
    }

    private int IndentOf(MdLine line) =>
        text.Substring(line.Start, Math.Max(0, Math.Min(line.Length, text.Length - line.Start))).TakeWhile(char.IsWhiteSpace).Count();

    private static FrameworkElement ListRow(int indent, FrameworkElement marker, FrameworkElement textBlock)
    {
        var row = Ui.Columns("18,*", marker, textBlock);
        row.Margin = new Thickness(indent * 14, 1, 0, 1);
        row.ColumnSpacing = 8;
        return row;
    }

    private FrameworkElement ImageView(string source, string alt)
    {
        var caption = string.IsNullOrWhiteSpace(alt) ? "Image" : alt;
        if (AttachmentImagePath(source) is not { } path)
        {
            return Ui.Text(caption, 13, null, Ui.TextSecondary, wrap: true);
        }
        var image = new Image
        {
            MaxHeight = 180,
            Stretch = Stretch.Uniform,
            HorizontalAlignment = HorizontalAlignment.Left,
        };
        var frame = new Border
        {
            Child = image,
            CornerRadius = new CornerRadius(6),
            Margin = new Thickness(0, 4, 0, 4),
            BorderBrush = Ui.CardStroke,
            BorderThickness = new Thickness(1),
        }.Tip(caption);
        frame.Tag = "image";
        frame.Tapped += async (_, e) =>
        {
            e.Handled = true;
            await OpenImageAsync(path);
        };
        image.ImageFailed += (_, _) => ShowImageCaption(frame, caption);
        _ = LoadLocalImage(image, frame, path, caption);
        return frame;
    }

    private static async Task OpenImageAsync(string fullPath)
    {
        try
        {
            if (!NoteImages.IsSafeExistingFile(fullPath)) return;
            var file = await StorageFile.GetFileFromPathAsync(fullPath);
            await Launcher.LaunchFileAsync(file);
        }
        catch
        {
        }
    }

    private static void ShowImageCaption(Border frame, string caption)
    {
        frame.Child = Ui.Text(caption, 13, null, Ui.TextSecondary, wrap: true);
        frame.Padding = new Thickness(8);
    }

    private static async Task LoadLocalImage(Image image, Border frame, string fullPath, string caption)
    {
        var bitmap = await LoadImageFromFileAsync(fullPath);
        if (bitmap is null) ShowImageCaption(frame, caption);
        else image.Source = bitmap;
    }

    private static async Task<BitmapImage?> LoadImageFromFileAsync(string fullPath)
    {
        try
        {
            if (!NoteImages.IsSafeExistingFile(fullPath)) return null;
            var info = new FileInfo(fullPath);
            if (info.Length <= 0 || info.Length > MaxPreviewImageBytes) return null;
            var bytes = await File.ReadAllBytesAsync(fullPath);
            using var stream = new InMemoryRandomAccessStream();
            using (var writer = new DataWriter(stream.GetOutputStreamAt(0)))
            {
                writer.WriteBytes(bytes);
                await writer.StoreAsync();
                await writer.FlushAsync();
                writer.DetachStream();
            }
            stream.Seek(0);
            var bitmap = new BitmapImage();
            await bitmap.SetSourceAsync(stream);
            return bitmap;
        }
        catch
        {
            return null;
        }
    }

    private (int Start, int Index)? pressedCheck;
    private bool checkToggled;

    private void OnPreviewPressed(object sender, PointerRoutedEventArgs e)
    {
        pressedCheck = CheckUnder(e.OriginalSource as DependencyObject);
        checkToggled = false;
    }

    private void OnPreviewReleased(object sender, PointerRoutedEventArgs e)
    {
        if (pressedCheck is not { } check) return;
        pressedCheck = null;
        if (checkToggled) return;
        var released = CheckUnder(e.OriginalSource as DependencyObject);
        if (released is not { } over || over.Start != check.Start) return;
        checkToggled = true;
        ToggleCheck(check.Start, check.Index);
        preview.DispatcherQueue.TryEnqueue(() => checkToggled = false);
    }

    private void ClearCheckPress()
    {
        pressedCheck = null;
    }

    private static (int Start, int Index)? CheckUnder(DependencyObject? source)
    {
        for (var node = source; node is not null; node = VisualTreeHelper.GetParent(node))
        {
            if (node is FrameworkElement { Tag: ValueTuple<int, int> check }) return check;
            if (node is Border { Tag: "preview" }) return null;
        }
        return null;
    }

    private void ToggleCheck(int start, int checkIndex)
    {
        text = MarkdownStyler.ToggleCheck(text, start, checkIndex);
        SetBoxText(text, text.Length, 0);
        RenderPreview();
        Changed?.Invoke();
        FocusLost?.Invoke();
    }

    private string? AttachmentImagePath(string source)
    {
        var found = NoteImages.ExtractLocalImages(shell.Model.StorePath, $"![]({source})");
        return found.Count == 1 ? found[0].FullPath : null;
    }
}
