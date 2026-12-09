const express = require("express");

const app = express();
const admin = express.Router();
const base = process.env.ADMIN_BASE;

admin.get("/stats", (req, res) => res.end());

app.use(base, admin);
