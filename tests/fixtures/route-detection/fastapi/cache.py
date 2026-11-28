class Cache:
    def get(self, path):
        return path


cache = Cache()


@cache.get("/x")
def cached():
    return 1
