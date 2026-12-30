using System.Text;

namespace Ermya.Graph;

internal static class NativeUtf8
{
    private static readonly UTF8Encoding Encoding = new(false, true);

    internal static byte[] Encode(string value) => Encoding.GetBytes(value);
    internal static int ByteCount(string value) => Encoding.GetByteCount(value);
    internal static string Decode(ByteView value) => Encoding.GetString(value.Copy());
}
