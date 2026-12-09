from fastapi import APIRouter, FastAPI
from api import orders
from items import router as items_router

app = FastAPI()


@app.get("/items/{item_id}")
def read_item(item_id: int):
    return {"item_id": item_id}


users = APIRouter(prefix="/users")


@users.get("/{user_id}")
def read_user(user_id: int):
    return {"user_id": user_id}


app.include_router(users, prefix="/api")
app.include_router(items_router, prefix="/api")
app.include_router(orders.router)
