class Service:
    def run(self):
        def inner_ignored():
            pass
    async def arun(self):
        pass

def helper():
    def nested_ignored():
        pass

async def fetch_data():
    pass
