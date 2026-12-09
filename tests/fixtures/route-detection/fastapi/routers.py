from config import ADMIN_PREFIX
from fastapi import APIRouter

router = APIRouter(prefix="/v1")
admin = APIRouter(prefix=ADMIN_PREFIX)


@router.get("/ping")
def ping():
    return "pong"


@admin.get("/stats")
def stats():
    return 1
