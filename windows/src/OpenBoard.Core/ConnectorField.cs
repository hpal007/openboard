using System.Globalization;
using System.Text.Json;

namespace OpenBoard.Core;

public static class ConnectorField
{
    /// What a field holds as the JSON its kind takes: a boolean, a number, a list, or text. The core
    /// checks it; text that isn't a number goes as it is, so its answer says what's wrong.
    public static string Json(string kind, string text) => kind switch
    {
        "mapping" => text,
        "toggle" => text == "true" ? "true" : "false",
        "number" when double.TryParse(text, NumberStyles.Float, CultureInfo.InvariantCulture, out var number)
            && double.IsFinite(number) => JsonSerializer.Serialize(number, ConnectorJsonContext.Default.Double),
        "list" => JsonSerializer.Serialize(text.Split('\n', '\r').Select(line => line.Trim()).Where(line => line.Length > 0).ToList(), ConnectorJsonContext.Default.ListString),
        _ => JsonSerializer.Serialize(text, ConnectorJsonContext.Default.String),
    };
}

[System.Text.Json.Serialization.JsonSerializable(typeof(double))]
[System.Text.Json.Serialization.JsonSerializable(typeof(List<string>))]
[System.Text.Json.Serialization.JsonSerializable(typeof(string))]
internal partial class ConnectorJsonContext : System.Text.Json.Serialization.JsonSerializerContext { }
