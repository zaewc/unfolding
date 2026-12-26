/** The stable code in the API's error envelope, or null when the body is not one. */
export async function errorCode(response: Response): Promise<string | null> {
  try {
    const body: unknown = await response.json();
    if (typeof body === "object" && body !== null && "error" in body) {
      const { error } = body;
      if (typeof error === "object" && error !== null && "code" in error) {
        return typeof error.code === "string" ? error.code : null;
      }
    }
  } catch {
    // Not JSON: treated like any other unusable answer.
  }
  return null;
}
