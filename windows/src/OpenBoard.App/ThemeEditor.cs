using System.Runtime.InteropServices.WindowsRuntime;
using Microsoft.UI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Microsoft.UI.Xaml.Shapes;
using OpenBoard.Core;
using Windows.System;

namespace OpenBoard.App;

public static class ThemeEditor
{
    private const double FieldWidth = 244;
    private const double FieldHeight = 184;

    private static readonly string[][] Presets =
    {
        new[] { "#E5484D", "#F76B15", "#FFC53D", "#46A758", "#12A594", "#0090FF", "#3E63DD", "#8E4EC6", "#D6409F" },
        new[] { "#F4C2C2", "#F8D5B5", "#F6E7A8", "#C8E6C0", "#B8E3DC", "#BBD8F2", "#C9C8F2", "#DCC6EE", "#F1C4DD" },
        new[] { "#FFFFFF", "#E4E4E4", "#C4C4C4", "#9C9C9C", "#747474", "#4E4E4E", "#2C2C2C", "#000000" },
    };

    public static FrameworkElement Build(MainWindow shell, Project project)
    {
        var model = shell.Model;
        Project draft = project with { ThemeColors = project.ThemeColors.ToList() };
        var handles = SpaceTheme.Colors(project).Select(hex => Hsb.FromHex(hex) ?? new Hsb(0.6, 0.5, 0.9)).ToList();
        var selected = 0;
        var page = 0;
        var root = new StackPanel { Spacing = 12, Padding = new Thickness(12), Width = 276 }.Id("theme-editor", L10n.Get("ThemeEditor_AccessibleName"));

        // 1. Top mode bar (Auto / Light / Dark)
        var modes = Ui.Row(8);
        modes.HorizontalAlignment = HorizontalAlignment.Center;
        var modeButtons = new Dictionary<ThemeMode, Microsoft.UI.Xaml.Controls.Primitives.ToggleButton>();

        // 2. Dotted color matrix canvas + draggable handles
        var field = new Canvas
        {
            Width = FieldWidth,
            Height = FieldHeight,
            Background = Ui.Transparent,
            IsTabStop = true,
            UseSystemFocusVisuals = true,
        }.Id("theme-field", L10n.Get("ThemeEditor_FieldAccessible"));
        var dotMatrix = new Image { Width = FieldWidth, Height = FieldHeight, IsHitTestVisible = false };
        field.Children.Add(dotMatrix);
        var handleLayer = new Canvas { IsHitTestVisible = false };
        field.Children.Add(handleLayer);

        var center = new Windows.Foundation.Point(FieldWidth / 2, FieldHeight / 2);
        var radius = Math.Min(FieldWidth, FieldHeight) / 2 - 14;
        var initialScale = shell.Content?.XamlRoot?.RasterizationScale ?? 1.0;
        dotMatrix.Source = DotMatrixField(radius, initialScale);
        root.Loaded += (_, _) =>
        {
            if (root.XamlRoot is { } xamlRoot)
            {
                dotMatrix.Source = DotMatrixField(radius, xamlRoot.RasterizationScale);
                xamlRoot.Changed += (_, _) => dotMatrix.Source = DotMatrixField(radius, xamlRoot.RasterizationScale);
            }
        };

        var removeButton = new Button
        {
            Content = Ui.Icon("", 12),
            Width = 44,
            Height = 28,
            Padding = new Thickness(0),
            Background = Ui.Transparent,
            BorderThickness = new Thickness(0),
            CornerRadius = new CornerRadius(6),
        }.Tip(L10n.Get("ThemeEditor_RemoveColorTip")).Id("theme-remove");

        var addButton = new Button
        {
            Content = Ui.Icon("", 12),
            Width = 44,
            Height = 28,
            Padding = new Thickness(0),
            Background = Ui.Transparent,
            BorderThickness = new Thickness(0),
            CornerRadius = new CornerRadius(6),
        }.Tip(L10n.Get("ThemeEditor_AddColorTip")).Id("theme-add");

        // 3. Swatches row (< dots >)
        var swatches = new Grid { HorizontalAlignment = HorizontalAlignment.Stretch };

        // 4. Bottom row: Arc wavy intensity slider + circular grain dial
        Action? syncIntensityVisual = null;
        Action? syncGrainVisual = null;
        Action? syncThemeBrushes = null;

        bool EditorIsDark() => draft.ThemeMode switch
        {
            ThemeMode.Light => false,
            ThemeMode.Dark => true,
            _ => Ui.IsDark,
        };

        void ApplyMode()
        {
            root.RequestedTheme = draft.ThemeMode switch
            {
                ThemeMode.Light => ElementTheme.Light,
                ThemeMode.Dark => ElementTheme.Dark,
                _ => ElementTheme.Default,
            };
            syncThemeBrushes?.Invoke();
        }

        void Publish()
        {
            draft.ThemeColors = handles.Select(handle => handle.Hex).ToList();
            draft.Color = draft.ThemeColors[0];
            model.PreviewTheme(draft with { });
        }

        void SetIntensity(double value)
        {
            var clamped = (long)Math.Clamp(Math.Round(value), 0, 100);
            if (draft.ThemeIntensity == clamped) return;
            draft.ThemeIntensity = clamped;
            syncIntensityVisual?.Invoke();
            RenderSwatches();
            Publish();
        }

        void SetGrain(double value)
        {
            var clamped = (long)Math.Clamp(Math.Round(value), 0, 100);
            if (draft.ThemeGrain == clamped) return;
            draft.ThemeGrain = clamped;
            syncGrainVisual?.Invoke();
            Publish();
        }

        var markers = new Ellipse[3];
        var dragging = (int?)null;
        for (var i = 0; i < markers.Length; i++)
        {
            var fill = new SolidColorBrush();
            var marker = new Ellipse
            {
                Width = 28,
                Height = 28,
                Fill = fill,
                Stroke = Ui.Solid(Colors.White),
            };
            markers[i] = marker;
            handleLayer.Children.Add(marker);
        }

        void Select(int index)
        {
            Motion.Scale(markers[selected], 1);
            selected = index;
            RenderHandles();
            Motion.Scale(markers[index], dragging is null ? 1.08f : 1.15f);
        }

        void RenderHandles()
        {
            for (var index = 0; index < markers.Length; index++)
            {
                var active = index < handles.Count;
                var marker = markers[index];
                marker.Visibility = active ? Visibility.Visible : Visibility.Collapsed;
                if (!active) continue;
                var color = Ui.Hex(handles[index].Hex);
                ((SolidColorBrush)marker.Fill).Color = color;
                var isSelected = index == selected;
                marker.Width = marker.Height = isSelected ? 28 : 22;
                marker.StrokeThickness = isSelected ? 3.5 : 2.5;
                Canvas.SetZIndex(marker, isSelected ? 2 : 1);
                var spot = Point(handles[index]);
                Canvas.SetLeft(marker, spot.X - marker.Width / 2);
                Canvas.SetTop(marker, spot.Y - marker.Height / 2);
            }
            addButton.IsEnabled = handles.Count < markers.Length;
            removeButton.IsEnabled = handles.Count > 1;
            addButton.Opacity = addButton.IsEnabled ? 1 : 0.35;
            removeButton.Opacity = removeButton.IsEnabled ? 1 : 0.35;
        }

        Windows.Foundation.Point Point(Hsb handle)
        {
            var angle = handle.Hue * 2 * Math.PI;
            var distance = handle.Saturation * radius;
            return new(center.X + Math.Cos(angle) * distance, center.Y - Math.Sin(angle) * distance);
        }

        (double Hue, double Saturation) At(Windows.Foundation.Point point)
        {
            var dx = point.X - center.X;
            var dy = center.Y - point.Y;
            var hue = Math.Atan2(dy, dx) / (2 * Math.PI);
            if (hue < 0) hue += 1;
            return (hue, Math.Min(1, Math.Sqrt(dx * dx + dy * dy) / radius));
        }

        field.PointerPressed += (_, e) =>
        {
            var point = e.GetCurrentPoint(field).Position;
            var nearest = handles.Select((handle, index) =>
            {
                var spot = Point(handle);
                return (index, distance: Math.Sqrt(Math.Pow(spot.X - point.X, 2) + Math.Pow(spot.Y - point.Y, 2)));
            }).Where(item => item.distance < 26).OrderBy(item => item.distance).Select(item => (int?)item.index).FirstOrDefault();
            dragging = nearest ?? selected;
            Select(dragging.Value);
            field.CapturePointer(e.Pointer);
            if (nearest is null) Drag(point);
            e.Handled = true;
        };
        field.PointerMoved += (_, e) =>
        {
            if (dragging is not null) Drag(e.GetCurrentPoint(field).Position);
        };
        field.PointerReleased += (_, e) =>
        {
            EndDrag();
            field.ReleasePointerCapture(e.Pointer);
        };
        field.PointerCaptureLost += (_, _) => EndDrag();
        field.KeyDown += (_, e) =>
        {
            var color = handles[selected];
            var (turn, reach) = e.Key switch
            {
                VirtualKey.Left => (-0.025, 0.0),
                VirtualKey.Right => (0.025, 0.0),
                VirtualKey.Up => (0.0, 0.05),
                VirtualKey.Down => (0.0, -0.05),
                _ => (0.0, 0.0),
            };
            if (turn == 0 && reach == 0) return;
            AdjustColor(selected, (color.Hue + turn + 1) % 1, Math.Clamp(color.Saturation + reach, 0, 1));
            e.Handled = true;
        };

        void EndDrag()
        {
            if (dragging is not { } index) return;
            dragging = null;
            Motion.Scale(markers[index], 1);
            RenderSwatches();
        }

        void Drag(Windows.Foundation.Point point)
        {
            if (dragging is not { } index || index >= handles.Count) return;
            var (hue, saturation) = At(point);
            AdjustColor(index, hue, saturation);
        }

        void AdjustColor(int index, double hue, double saturation)
        {
            if (draft.ThemeIntensity == 0) SetIntensity(50);
            if (index == 0)
            {
                var old = handles[0];
                var turn = hue - old.Hue;
                var reach = saturation - old.Saturation;
                for (var other = 0; other < handles.Count; other++)
                {
                    var handle = handles[other];
                    handles[other] = other == 0
                        ? handle with { Hue = hue, Saturation = saturation }
                        : handle with { Hue = ((handle.Hue + turn) % 1 + 1) % 1, Saturation = Math.Clamp(handle.Saturation + reach, 0, 1) };
                }
            }
            else
            {
                handles[index] = handles[index] with { Hue = hue, Saturation = saturation };
            }
            RenderHandles();
            Publish();
        }

        addButton.Click += (_, _) =>
        {
            if (handles.Count >= 3) return;
            var last = handles[^1];
            handles.Add(new Hsb((last.Hue + 0.18) % 1, Math.Max(0.35, last.Saturation), last.Brightness));
            selected = handles.Count - 1;
            RenderHandles();
            Publish();
        };
        removeButton.Click += (_, _) =>
        {
            if (handles.Count <= 1) return;
            handles.RemoveAt(selected < handles.Count ? selected : handles.Count - 1);
            selected = Math.Min(selected, handles.Count - 1);
            RenderHandles();
            Publish();
        };

        void RenderModes()
        {
            foreach (var (mode, glyph, tip) in new[] { (ThemeMode.Auto, "", L10n.Get("ThemeEditor_ModeAutoTip")), (ThemeMode.Light, "", L10n.Get("ThemeEditor_ModeLightTip")), (ThemeMode.Dark, "", L10n.Get("ThemeEditor_ModeDarkTip")) })
            {
                if (modeButtons.TryGetValue(mode, out var existing))
                {
                    existing.IsChecked = draft.ThemeMode == mode;
                    continue;
                }
                var button = new Microsoft.UI.Xaml.Controls.Primitives.ToggleButton
                {
                    Content = Ui.Icon(glyph, 14),
                    IsChecked = draft.ThemeMode == mode,
                    Width = 36,
                    Height = 30,
                    Padding = new Thickness(0),
                    CornerRadius = new CornerRadius(8),
                    BorderThickness = new Thickness(0),
                }.Tip(tip).Id($"theme-mode-{mode.ToString().ToLowerInvariant()}");
                button.Click += (_, _) =>
                {
                    draft.ThemeMode = mode;
                    RenderModes();
                    ApplyMode();
                    Publish();
                };
                modeButtons.Add(mode, button);
                modes.Children.Add(button);
            }
        }

        void Recolor(Hsb swatch)
        {
            if (draft.ThemeIntensity == 0) SetIntensity(50);
            var first = handles[0];
            for (var index = 0; index < handles.Count; index++)
            {
                var handle = handles[index];
                handles[index] = swatch.Saturation < 0.05
                    ? new Hsb(handle.Hue, 0, swatch.Brightness)
                    : new Hsb(((swatch.Hue + handle.Hue - first.Hue) % 1 + 1) % 1, Math.Clamp(swatch.Saturation + handle.Saturation - first.Saturation, 0.15, 1), swatch.Brightness);
            }
            handles[0] = swatch;
            RenderHandles();
            RenderSwatches();
            Publish();
        }

        void RenderSwatches()
        {
            swatches.Children.Clear();
            var dark = EditorIsDark();
            var navInk = Ui.Solid(dark ? Ui.Argb(0xC5, 0xFF, 0xFF, 0xFF) : Ui.Argb(0x9E, 0, 0, 0));
            var strokeInk = Ui.Solid(dark ? Ui.Argb(0x28, 0xFF, 0xFF, 0xFF) : Ui.Argb(0x24, 0, 0, 0));
            var activeRing = Ui.Solid(dark ? Colors.White : Ui.Argb(0xE4, 0, 0, 0));
            var prev = new Button
            {
                Content = Ui.Icon(L10n.Chevron(forward: false), 10, navInk),
                Width = 18,
                Height = 24,
                Padding = new Thickness(0),
                Background = Ui.Transparent,
                BorderThickness = new Thickness(0),
                MinWidth = 0,
            }.Tip(L10n.Get("ThemeEditor_PrevPaletteTip")).Id("theme-page-prev");
            prev.Click += (_, _) =>
            {
                page = (page + Presets.Length - 1) % Presets.Length;
                RenderSwatches();
            };

            var next = new Button
            {
                Content = Ui.Icon(L10n.Chevron(forward: true), 10, navInk),
                Width = 18,
                Height = 24,
                Padding = new Thickness(0),
                Background = Ui.Transparent,
                BorderThickness = new Thickness(0),
                MinWidth = 0,
            }.Tip(L10n.Get("ThemeEditor_NextPaletteTip")).Id("theme-page-next");
            next.Click += (_, _) =>
            {
                page = (page + 1) % Presets.Length;
                RenderSwatches();
            };

            var row = Ui.Row(4);
            row.HorizontalAlignment = HorizontalAlignment.Center;
            row.VerticalAlignment = VerticalAlignment.Center;
            var currentHex = draft.ThemeIntensity == 0 ? null : handles[0].Hex;
            Border Ring(bool chosen, Brush? fill) => new()
            {
                Width = 20,
                Height = 20,
                CornerRadius = new CornerRadius(10),
                Background = fill ?? Ui.Transparent,
                BorderBrush = chosen ? activeRing : strokeInk,
                BorderThickness = new Thickness(chosen ? 2 : 1),
            };
            if (page == 2)
            {
                var off = new Button { Content = Ring(draft.ThemeIntensity == 0, null), Padding = new Thickness(0), Background = Ui.Transparent, BorderThickness = new Thickness(0), MinWidth = 0 }
                    .Tip(L10n.Get("ThemeEditor_NoColorTip")).Id("theme-no-color");
                off.Click += (_, _) => SetIntensity(0);
                row.Children.Add(off);
            }
            foreach (var hex in Presets[page])
            {
                var swatch = Hsb.FromHex(hex) ?? new Hsb(0, 0, 0.5);
                var button = new Button
                {
                    Content = Ring(string.Equals(currentHex, swatch.Hex, StringComparison.OrdinalIgnoreCase), Ui.HexBrush(hex)),
                    Padding = new Thickness(0),
                    Background = Ui.Transparent,
                    BorderThickness = new Thickness(0),
                    MinWidth = 0,
                }.Tip(hex).Id($"theme-swatch-{hex.TrimStart('#')}");
                button.Click += (_, _) => Recolor(swatch);
                row.Children.Add(button);
            }

            swatches.Children.Add(Ui.Columns("auto,*,auto", prev, row, next));
        }

        // Arc-style wavy intensity slider
        const double waveWidth = 194;
        const double waveHeight = 36;
        var waveCanvas = new Canvas
        {
            Width = waveWidth,
            Height = waveHeight,
            Background = Ui.Transparent,
        };
        var waveHost = new ContentControl
        {
            Content = waveCanvas,
            IsTabStop = true,
            UseSystemFocusVisuals = true,
        }.Tip(L10n.Get("ThemeEditor_IntensityTip")).Id("theme-intensity", L10n.Get("ThemeEditor_IntensityTip"));
        var waveBg = new Border
        {
            Width = waveWidth,
            Height = 28,
            CornerRadius = new CornerRadius(14),
            Background = Ui.SubtleSecondary,
            BorderBrush = Ui.CardStroke,
            BorderThickness = new Thickness(1),
            IsHitTestVisible = false,
        };
        Canvas.SetTop(waveBg, (waveHeight - 28) / 2);
        waveCanvas.Children.Add(waveBg);

        var waveLine = new Polyline
        {
            Stroke = Ui.TextTertiary,
            StrokeThickness = 2,
            StrokeLineJoin = PenLineJoin.Round,
            StrokeStartLineCap = PenLineCap.Round,
            StrokeEndLineCap = PenLineCap.Round,
            IsHitTestVisible = false,
        };
        for (var x = 14.0; x <= waveWidth - 14.0; x += 2.0)
        {
            var t = (x - 14.0) / (waveWidth - 28.0);
            var y = waveHeight / 2 + Math.Sin(t * Math.PI * 10) * 6.0;
            waveLine.Points.Add(new Windows.Foundation.Point(x, y));
        }
        waveCanvas.Children.Add(waveLine);

        var waveThumb = new Border
        {
            Width = 10,
            Height = 30,
            CornerRadius = new CornerRadius(5),
            Background = Ui.Solid(Colors.White),
            BorderBrush = Ui.Solid(Ui.Argb(0x33, 0, 0, 0)),
            BorderThickness = new Thickness(1),
            IsHitTestVisible = false,
        };
        Canvas.SetTop(waveThumb, (waveHeight - 30) / 2);
        waveCanvas.Children.Add(waveThumb);

        var tintLabel = Ui.Text(L10n.Format("ThemeEditor_TintPercent", L10n.Number(draft.ThemeIntensity)), 11, null, Ui.TextSecondary);
        tintLabel.HorizontalAlignment = HorizontalAlignment.Center;

        syncIntensityVisual = () =>
        {
            var fraction = Math.Clamp(draft.ThemeIntensity / 100.0, 0, 1);
            Canvas.SetLeft(waveThumb, 10 + fraction * (waveWidth - 20 - waveThumb.Width));
            tintLabel.Text = draft.ThemeIntensity == 0 ? L10n.Get("ThemeEditor_TintOff") : L10n.Format("ThemeEditor_TintPercent", L10n.Number(draft.ThemeIntensity));
        };

        var draggingWave = false;
        void DragWave(double x)
        {
            var fraction = Math.Clamp((x - 14.0) / (waveWidth - 28.0), 0, 1);
            SetIntensity(fraction * 100.0);
        }
        waveCanvas.PointerPressed += (_, e) =>
        {
            draggingWave = true;
            waveCanvas.CapturePointer(e.Pointer);
            DragWave(e.GetCurrentPoint(waveCanvas).Position.X);
            e.Handled = true;
        };
        waveCanvas.PointerMoved += (_, e) =>
        {
            if (draggingWave) DragWave(e.GetCurrentPoint(waveCanvas).Position.X);
        };
        waveCanvas.PointerReleased += (_, e) =>
        {
            draggingWave = false;
            waveCanvas.ReleasePointerCapture(e.Pointer);
        };
        waveCanvas.PointerCaptureLost += (_, _) => draggingWave = false;
        waveHost.KeyDown += (_, e) =>
        {
            if (e.Key == VirtualKey.Left) { SetIntensity(draft.ThemeIntensity - 5); e.Handled = true; }
            else if (e.Key == VirtualKey.Right) { SetIntensity(draft.ThemeIntensity + 5); e.Handled = true; }
        };

        // Arc-style circular grain dial
        const double dialSize = 36;
        var dialCanvas = new Canvas
        {
            Width = dialSize,
            Height = dialSize,
            Background = Ui.Transparent,
        };
        var dialHost = new ContentControl
        {
            Content = dialCanvas,
            IsTabStop = true,
            UseSystemFocusVisuals = true,
        }.Tip(L10n.Get("ThemeEditor_GrainTip")).Id("theme-grain", L10n.Get("ThemeEditor_GrainTip"));
        var dialRing = new Ellipse
        {
            Width = dialSize - 2,
            Height = dialSize - 2,
            Stroke = Ui.TextTertiary,
            StrokeThickness = 1.5,
            StrokeDashArray = new DoubleCollection { 1.5, 2.0 },
            IsHitTestVisible = false,
        };
        Canvas.SetLeft(dialRing, 1);
        Canvas.SetTop(dialRing, 1);
        dialCanvas.Children.Add(dialRing);

        var dialTick = new Line
        {
            Stroke = Ui.TextPrimary,
            StrokeThickness = 2.5,
            StrokeStartLineCap = PenLineCap.Round,
            StrokeEndLineCap = PenLineCap.Round,
            IsHitTestVisible = false,
        };
        dialCanvas.Children.Add(dialTick);

        var grainLabel = Ui.Text(L10n.Format("ThemeEditor_GrainPercent", L10n.Number(draft.ThemeGrain)), 11, null, Ui.TextSecondary);
        grainLabel.HorizontalAlignment = HorizontalAlignment.Center;

        syncGrainVisual = () =>
        {
            var fraction = Math.Clamp(draft.ThemeGrain / 100.0, 0, 1);
            var angle = (-180.0 + fraction * 270.0) * Math.PI / 180.0;
            var cx = dialSize / 2;
            var cy = dialSize / 2;
            dialTick.X1 = cx + Math.Cos(angle) * 8;
            dialTick.Y1 = cy + Math.Sin(angle) * 8;
            dialTick.X2 = cx + Math.Cos(angle) * 14;
            dialTick.Y2 = cy + Math.Sin(angle) * 14;
            grainLabel.Text = draft.ThemeGrain == 0 ? L10n.Get("ThemeEditor_GrainOff") : L10n.Format("ThemeEditor_GrainPercent", L10n.Number(draft.ThemeGrain));
        };

        var draggingDial = false;
        double dialStartY = 0;
        long dialStartValue = 0;
        dialCanvas.PointerPressed += (_, e) =>
        {
            draggingDial = true;
            dialStartY = e.GetCurrentPoint(dialCanvas).Position.Y;
            dialStartValue = draft.ThemeGrain;
            dialCanvas.CapturePointer(e.Pointer);
            e.Handled = true;
        };
        dialCanvas.PointerMoved += (_, e) =>
        {
            if (!draggingDial) return;
            var dy = dialStartY - e.GetCurrentPoint(dialCanvas).Position.Y;
            SetGrain(dialStartValue + dy * 1.5);
        };
        dialCanvas.PointerReleased += (_, e) =>
        {
            draggingDial = false;
            dialCanvas.ReleasePointerCapture(e.Pointer);
        };
        dialCanvas.PointerCaptureLost += (_, _) => draggingDial = false;
        dialCanvas.PointerWheelChanged += (_, e) =>
        {
            var delta = e.GetCurrentPoint(dialCanvas).Properties.MouseWheelDelta;
            SetGrain(draft.ThemeGrain + (delta > 0 ? 10 : -10));
            e.Handled = true;
        };
        dialHost.KeyDown += (_, e) =>
        {
            if (e.Key is VirtualKey.Left or VirtualKey.Down) { SetGrain(draft.ThemeGrain - 5); e.Handled = true; }
            else if (e.Key is VirtualKey.Right or VirtualKey.Up) { SetGrain(draft.ThemeGrain + 5); e.Handled = true; }
        };

        RenderModes();
        RenderHandles();
        RenderSwatches();
        syncIntensityVisual();
        syncGrainVisual();

        var stopControls = Ui.Row(28, removeButton, addButton);
        stopControls.HorizontalAlignment = HorizontalAlignment.Center;
        stopControls.Margin = new Thickness(0, 0, 0, 6);

        var matrixCard = new Border
        {
            CornerRadius = new CornerRadius(14),
            Background = Ui.SubtleSecondary,
            BorderBrush = Ui.CardStroke,
            BorderThickness = new Thickness(1),
            Padding = new Thickness(4, 6, 4, 4),
            Child = Ui.Column(2, modes, field.Center(), stopControls),
        };

        var tintColumn = Ui.Column(3, waveHost, tintLabel);
        var grainColumn = Ui.Column(3, dialHost.Center(), grainLabel);
        var bottomRow = Ui.Columns("*,auto", tintColumn, grainColumn);
        bottomRow.ColumnSpacing = 10;

        syncThemeBrushes = () =>
        {
            var dark = EditorIsDark();
            var primary = Ui.Solid(dark ? Ui.Argb(0xFF, 0xFF, 0xFF, 0xFF) : Ui.Argb(0xE4, 0, 0, 0));
            var secondary = Ui.Solid(dark ? Ui.Argb(0xC5, 0xFF, 0xFF, 0xFF) : Ui.Argb(0x9E, 0, 0, 0));
            var tertiary = Ui.Solid(dark ? Ui.Argb(0x87, 0xFF, 0xFF, 0xFF) : Ui.Argb(0x68, 0, 0, 0));
            var subtle = Ui.Solid(dark ? Ui.Argb(0x11, 0xFF, 0xFF, 0xFF) : Ui.Argb(0x0A, 0, 0, 0));
            var stroke = Ui.Solid(dark ? Ui.Argb(0x22, 0xFF, 0xFF, 0xFF) : Ui.Argb(0x22, 0, 0, 0));

            matrixCard.Background = subtle;
            matrixCard.BorderBrush = stroke;
            waveBg.Background = subtle;
            waveBg.BorderBrush = stroke;
            waveLine.Stroke = tertiary;
            waveThumb.Background = dark ? Ui.Solid(Colors.White) : Ui.Solid(Ui.Argb(0xFF, 0x20, 0x20, 0x24));
            waveThumb.BorderBrush = dark ? Ui.Solid(Ui.Argb(0x33, 0, 0, 0)) : Ui.Solid(Ui.Argb(0x33, 0xFF, 0xFF, 0xFF));
            dialRing.Stroke = tertiary;
            dialTick.Stroke = primary;
            tintLabel.Foreground = secondary;
            grainLabel.Foreground = secondary;
            RenderSwatches();
        };

        root.Children.Add(matrixCard);
        root.Children.Add(swatches);
        root.Children.Add(bottomRow);
        ApplyMode();
        return root;
    }

    private static readonly Dictionary<int, WriteableBitmap> CachedMatrices = new();

    private static WriteableBitmap DotMatrixField(double radius, double scale)
    {
        var clamped = Math.Clamp(scale, 1.0, 4.0);
        var key = (int)Math.Round(clamped * 100);
        if (CachedMatrices.TryGetValue(key, out var cached)) return cached;

        var width = Math.Max(1, (int)Math.Round(FieldWidth * clamped));
        var height = Math.Max(1, (int)Math.Round(FieldHeight * clamped));
        var pixels = new byte[width * height * 4];
        const int step = 14;
        var dotRadius = 1.6 * clamped;
        var pad = (int)Math.Ceiling(dotRadius) + 1;
        var cx = FieldWidth / 2;
        var cy = FieldHeight / 2;

        for (var gy = step / 2; gy < (int)FieldHeight; gy += step)
        {
            for (var gx = step / 2; gx < (int)FieldWidth; gx += step)
            {
                var dx = gx - cx;
                var dy = cy - gy;
                var dist = Math.Sqrt(dx * dx + dy * dy);
                var hue = (Math.Atan2(dy, dx) / (2 * Math.PI) + 1) % 1;
                var sat = Math.Clamp(dist / (radius * 1.15), 0.12, 1.0);
                var (r, g, b) = new Hsb(hue, sat, 0.96).Rgb();
                var dotAlpha = Math.Clamp(0.28 + 0.55 * (dist / (radius * 1.1)), 0.25, 0.85);

                var sx = gx * clamped;
                var sy = gy * clamped;
                var minY = Math.Max(0, (int)Math.Floor(sy) - pad);
                var maxY = Math.Min(height - 1, (int)Math.Ceiling(sy) + pad);
                var minX = Math.Max(0, (int)Math.Floor(sx) - pad);
                var maxX = Math.Min(width - 1, (int)Math.Ceiling(sx) + pad);

                for (var py = minY; py <= maxY; py++)
                {
                    for (var px = minX; px <= maxX; px++)
                    {
                        var dd = Math.Sqrt((px + 0.5 - sx) * (px + 0.5 - sx) + (py + 0.5 - sy) * (py + 0.5 - sy));
                        var cov = Math.Clamp(dotRadius + 0.5 - dd, 0, 1) * dotAlpha;
                        if (cov <= 0) continue;
                        var idx = (py * width + px) * 4;
                        pixels[idx] = (byte)(b * 255 * cov);
                        pixels[idx + 1] = (byte)(g * 255 * cov);
                        pixels[idx + 2] = (byte)(r * 255 * cov);
                        pixels[idx + 3] = (byte)(255 * cov);
                    }
                }
            }
        }

        var bitmap = new WriteableBitmap(width, height);
        using (var stream = bitmap.PixelBuffer.AsStream()) stream.Write(pixels, 0, pixels.Length);
        bitmap.Invalidate();
        CachedMatrices[key] = bitmap;
        return bitmap;
    }
}
