const express = require("express");

const app = express();
const router = express.Router();

app.get("/health", (req, res) => {
  res.send("ok");
});

router.post("/items", (req, res) => {
  res.status(201).end();
});

app.use("/api", router);
app.listen(3000);
